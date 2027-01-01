//! Answers the requests of one connection. The main thread shows the dialogs, because macOS
//! allows them there only. One thread reads stdin and one does the file work, so an open dialog
//! never blocks a file.

use std::io::{self, Read};
use std::sync::mpsc::{self, Receiver, Sender};
use std::{process, thread};

use serde_json::{Value, json};

use crate::error::Error;
use crate::protocol::{self, Chunk, Request};
use crate::write::Writes;
use crate::{VERSION, dialogs, install, read};

enum Job {
    Read(Value, String),
    Write(Value, Chunk),
    AbortWrite(Value, Error),
}

pub fn run() -> ! {
    install::remove_old_copies();
    let (dialog_sender, dialog_queue) = mpsc::channel();
    thread::spawn(move || {
        read_requests(io::stdin().lock(), &dialog_sender);
        install::remove_if_uninstalled();
        // This also closes a dialog that is still open.
        process::exit(0);
    });
    for (id, request) in dialog_queue {
        protocol::reply(&id, dialogs::answer(request));
    }
    loop {
        thread::park();
    }
}

/// Returns when the input ends and the file work that arrived before is done.
fn read_requests(mut input: impl Read, dialogs: &Sender<(Value, Request)>) {
    let (jobs, queue) = mpsc::channel();
    let worker = thread::spawn(move || work(queue));

    while let Ok(Some(bytes)) = protocol::read_frame(&mut input) {
        let Some(message) = protocol::parse(&bytes) else {
            continue;
        };
        let id = message.id;
        let job = match message.request {
            Ok(Request::Read { path }) => Job::Read(id, path),
            Ok(Request::Write(chunk)) => Job::Write(id, chunk),
            Err(error) if message.is_write => Job::AbortWrite(id, error),
            Err(error) => {
                protocol::reply(&id, Err(error));
                continue;
            }
            Ok(Request::Hello) => {
                let result = json!({ "version": VERSION, "protocol": protocol::PROTOCOL });
                protocol::reply(&id, Ok(result));
                continue;
            }
            Ok(request) => {
                // The receiver lives as long as the process.
                let _ = dialogs.send((id, request));
                continue;
            }
        };
        // The worker only stops when this sender goes.
        let _ = jobs.send(job);
    }

    drop(jobs);
    let _ = worker.join();
}

fn work(queue: Receiver<Job>) {
    let mut writes = Writes::default();
    for job in queue {
        match job {
            Job::Read(id, path) => {
                let reply = read::read(&path, |data| protocol::data(&id, data));
                protocol::reply(&id, reply);
            }
            Job::Write(id, chunk) => {
                if let Some(reply) = writes.add(&id, chunk) {
                    protocol::reply(&id, reply.map(|()| json!({})));
                }
            }
            Job::AbortWrite(id, error) => {
                writes.abort(&id);
                protocol::reply(&id, Err(error));
            }
        }
    }
}
