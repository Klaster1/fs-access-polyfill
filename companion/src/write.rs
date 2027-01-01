//! Writes go to a temporary file that then replaces the target, so no reader sees half a file.

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::Duration;

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::Value;

use crate::error::{Action, BAD_REQUEST, Error, READ_ONLY, Result};
use crate::protocol::Chunk;
use crate::{gate, names, sys};

/// The write requests that wait for more chunks, by request id.
#[derive(Default)]
pub struct Writes(HashMap<String, State>);

enum State {
    Open {
        path: String,
        file: Pending,
    },
    /// The request already has its error. Its later chunks must not start a new file.
    Failed,
}

impl Writes {
    /// Returns the reply when the request is over.
    pub fn add(&mut self, id: &Value, chunk: Chunk) -> Option<Result<()>> {
        let id = id.to_string();
        let last = chunk.last;
        let state = self.0.remove(&id);
        if matches!(state, Some(State::Failed)) {
            if !last {
                self.0.insert(id, State::Failed);
            }
            return None;
        }
        match advance(state, chunk) {
            Ok(Some(state)) => {
                self.0.insert(id, state);
                None
            }
            Ok(None) => Some(Ok(())),
            Err(error) => {
                if !last {
                    self.0.insert(id, State::Failed);
                }
                Some(Err(error))
            }
        }
    }

    /// Drops what a request has written so far and ignores the rest of it.
    pub fn abort(&mut self, id: &Value) {
        self.0.insert(id.to_string(), State::Failed);
    }
}

fn advance(state: Option<State>, chunk: Chunk) -> Result<Option<State>> {
    let failed = |error| Error::from_io(&error, Action::Write);
    let (path, mut file) = match state {
        Some(State::Open { path, file }) if path == chunk.path => (path, file),
        Some(_) => return Err(BAD_REQUEST),
        None => {
            let target = gate::check(&chunk.path)?;
            (chunk.path, Pending::create(target)?)
        }
    };
    let data = STANDARD
        .decode(chunk.data)
        .map_err(|_| Error::new("DataError", "The data is not valid Base64."))?;
    file.write(&data).map_err(failed)?;
    if !chunk.last {
        return Ok(Some(State::Open { path, file }));
    }
    file.commit(&chunk.origin).map_err(failed)?;
    Ok(None)
}

/// A temporary file next to its target. Dropping it removes the file.
struct Pending {
    target: PathBuf,
    temporary: PathBuf,
    file: Option<File>,
    keep: bool,
}

impl Pending {
    fn create(target: PathBuf) -> Result<Self> {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let failed = |error| Error::from_io(&error, Action::Write);
        // A write never creates a file: the user may have deleted it.
        let metadata = retry(|| fs::metadata(&target)).map_err(failed)?;
        if metadata.is_file() && metadata.permissions().readonly() {
            return Err(READ_ONLY);
        }
        let number = COUNT.fetch_add(1, Ordering::Relaxed);
        let name = format!("~fs-access-polyfill-{}-{number}.tmp", std::process::id());
        let temporary = target.with_file_name(name);
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        sys::keep_private(&mut options);
        let file = options.open(&temporary).map_err(failed)?;
        Ok(Self {
            target,
            temporary,
            file: Some(file),
            keep: false,
        })
    }

    fn write(&mut self, data: &[u8]) -> io::Result<()> {
        match &mut self.file {
            Some(file) => file.write_all(data),
            None => Ok(()),
        }
    }

    fn commit(&mut self, origin: &str) -> io::Result<()> {
        retry(|| sys::prepare(&self.temporary, &self.target, &names::single_line(origin)))?;
        if let Some(file) = self.file.take() {
            file.sync_all()?;
        }
        retry(|| {
            // A failed replace can take the target away. The new content must still get its name then.
            if !self.keep {
                fs::metadata(&self.target)?;
            }
            sys::replace(&self.temporary, &self.target, &mut self.keep)
        })
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        drop(self.file.take());
        if !self.keep {
            // After a successful replace the file is already gone.
            let _ = fs::remove_file(&self.temporary);
        }
    }
}

/// Retries for a moment. Sync clients hold files open, or replace them by delete and rename.
pub fn retry<T>(mut action: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let mut delay = Duration::from_millis(20);
    loop {
        let result = action();
        let again = matches!(&result, Err(error)
            if error.kind() == io::ErrorKind::NotFound || sys::is_busy(error));
        if !again || delay > Duration::from_millis(640) {
            return result;
        }
        thread::sleep(delay);
        delay *= 2;
    }
}

/// Leaves an empty file, as Chrome's save picker does.
pub fn empty(path: &Path) -> Result<()> {
    retry(|| {
        OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(path)
    })
    .map(drop)
    .map_err(|error| Error::from_io(&error, Action::Write))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_for_a_file_that_comes_back() {
        let mut attempts = 0;
        let result = retry(|| {
            attempts += 1;
            match attempts {
                1..3 => Err(io::ErrorKind::NotFound.into()),
                _ => Ok(attempts),
            }
        });
        assert_eq!(result.unwrap(), 3);
    }
}
