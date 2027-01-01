//! A client of the companion in host mode.

// Each test file uses its own part of this.
#![allow(dead_code)]

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

pub const EXE: &str = env!("CARGO_BIN_EXE_fs-access-polyfill");
pub const EXTENSION_ID: &str = "{8957fa5e-1a0d-4850-9296-044a8d3d2c3f}";
const TIMEOUT: Duration = Duration::from_secs(20);

/// An empty folder that the companion accepts. The system's temporary folder is in AppData.
pub fn folder(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    folder
}

pub fn frame(message: &[u8]) -> Vec<u8> {
    let mut frame = (message.len() as u32).to_ne_bytes().to_vec();
    frame.extend(message);
    frame
}

/// Reads messages on a thread, so a silent companion fails a test and doesn't hang it.
pub fn messages(mut output: impl Read + Send + 'static) -> Receiver<Value> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        loop {
            let mut length = [0; 4];
            if output.read_exact(&mut length).is_err() {
                return;
            }
            let mut message = vec![0; u32::from_ne_bytes(length) as usize];
            output.read_exact(&mut message).unwrap();
            // Firefox drops a larger message.
            assert!(message.len() < 1024 * 1024);
            if sender
                .send(serde_json::from_slice(&message).unwrap())
                .is_err()
            {
                return;
            }
        }
    });
    receiver
}

pub fn next(messages: &Receiver<Value>) -> Value {
    messages.recv_timeout(TIMEOUT).expect("no reply")
}

pub fn wait(child: &mut Child) -> ExitStatus {
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        assert!(start.elapsed() < TIMEOUT, "the process did not end");
        thread::sleep(Duration::from_millis(20));
    }
}

pub struct Host {
    child: Child,
    input: Option<ChildStdin>,
    output: Receiver<Value>,
}

impl Host {
    pub fn start() -> Self {
        Self::spawn(&mut Command::new(EXE))
    }

    pub fn spawn(command: &mut Command) -> Self {
        let mut child = command
            .args(["manifest.json", EXTENSION_ID])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = child.stdin.take();
        let output = messages(child.stdout.take().unwrap());
        Self {
            child,
            input,
            output,
        }
    }

    pub fn send_bytes(&mut self, message: &[u8]) {
        let input = self.input.as_mut().unwrap();
        input.write_all(&frame(message)).unwrap();
        input.flush().unwrap();
    }

    pub fn send(&mut self, message: Value) {
        self.send_bytes(message.to_string().as_bytes());
    }

    pub fn next(&self) -> Value {
        next(&self.output)
    }

    pub fn request(&mut self, message: Value) -> Value {
        self.send(message);
        self.next()
    }

    /// The content and the final message of a read.
    pub fn read(&mut self, path: &Path) -> (Vec<u8>, usize, Value) {
        self.send(json!({ "id": "read", "op": "read", "path": path }));
        let mut content = Vec::new();
        let mut chunks = 0;
        loop {
            let message = self.next();
            assert_eq!(message["id"], "read");
            let Some(data) = message["data"].as_str() else {
                return (content, chunks, message);
            };
            content.extend(STANDARD.decode(data).unwrap());
            chunks += 1;
        }
    }

    pub fn write_chunk(&mut self, id: u32, path: &Path, data: &[u8], last: bool) {
        self.send(json!({
            "id": id, "op": "write", "path": path, "origin": "https://app.test",
            "data": STANDARD.encode(data), "last": last,
        }));
    }

    pub fn write(&mut self, path: &Path, data: &[u8]) -> Value {
        self.write_chunk(1, path, data, true);
        self.next()
    }

    /// Closes the input, as Firefox does, and waits for the exit.
    pub fn close(mut self) {
        drop(self.input.take());
        assert!(wait(&mut self.child).success());
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub fn error(message: &Value) -> &str {
    message["error"]["name"].as_str().unwrap_or("no error")
}

/// The names in a folder, to show that no temporary file stays.
pub fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}
