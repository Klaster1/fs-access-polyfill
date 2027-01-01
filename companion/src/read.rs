use std::fs::{self, File};
use std::io::Read;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

use crate::error::{Action, Error, Result};
use crate::gate;

const MAX_SIZE: u64 = 512 * 1024 * 1024;
// Base64 adds a third, and Firefox drops a message over 1 MB.
const CHUNK: usize = 512 * 1024;
const ATTEMPTS: u32 = 4;

/// Sends the content in Base64 chunks and returns the result of the request.
pub fn read(path: &str, mut send: impl FnMut(&str)) -> Result<Value> {
    let real = gate::check(path)?;
    let (data, modified) = snapshot(&real)?;
    for chunk in data.chunks(CHUNK) {
        send(&STANDARD.encode(chunk));
    }
    let since_epoch = modified.duration_since(UNIX_EPOCH).unwrap_or_default();
    let kind = mime_guess::from_path(&real).first_raw().unwrap_or_default();
    Ok(json!({ "lastModified": since_epoch.as_millis() as u64, "type": kind }))
}

/// Reads the whole file before anything goes out, so a page never gets a mix of two versions.
fn snapshot(path: &Path) -> Result<(Vec<u8>, SystemTime)> {
    let failed = |error| Error::from_io(&error, Action::Read);
    let too_large = Error::new("NotReadableError", "The file is larger than 512 MB.");
    // Opening a pipe would block until another program writes to it.
    if !fs::metadata(path).map_err(failed)?.is_file() {
        return Err(Error::new("NotReadableError", "This is not a file."));
    }
    for _ in 0..ATTEMPTS {
        let mut file = File::open(path).map_err(failed)?;
        let state = |file: &File| -> std::io::Result<(u64, SystemTime)> {
            let metadata = file.metadata()?;
            Ok((metadata.len(), metadata.modified()?))
        };
        let before = state(&file).map_err(failed)?;
        if before.0 > MAX_SIZE {
            return Err(too_large);
        }
        let mut data = Vec::with_capacity(before.0 as usize);
        (&mut file)
            .take(MAX_SIZE + 1)
            .read_to_end(&mut data)
            .map_err(failed)?;
        if state(&file).map_err(failed)? == before && data.len() as u64 == before.0 {
            return Ok((data, before.1));
        }
    }
    Err(Error::new(
        "NotReadableError",
        "The file changed while it was being read.",
    ))
}
