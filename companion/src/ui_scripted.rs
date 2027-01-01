//! Stands in for the dialogs in browser tests. It shows nothing.
//!
//! The JSON file that `FS_ACCESS_POLYFILL_ANSWERS` names answers each dialog, such as
//! `{"pick": ["C:\\data\\a.json"], "allow": true}`. Without `pick`, the user closed the picker.
//! Each request goes as one JSON line to the same path with `.log` added.

use std::env;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Deserialize;
use serde_json::{Value, json};

use crate::dialogs::{PickDialog, Question};
use crate::error::Result;

// A test that picks a refused file would get the picker again and again.
static REFUSED: AtomicBool = AtomicBool::new(false);

#[derive(Default, Deserialize)]
struct Answers {
    #[serde(default)]
    pick: Vec<PathBuf>,
    #[serde(default)]
    allow: bool,
}

pub fn pick(options: &PickDialog) -> Option<Vec<PathBuf>> {
    if REFUSED.swap(false, Ordering::Relaxed) {
        return None;
    }
    let dialog = match options.save {
        true => "save",
        false => "open",
    };
    let mut paths = ask(dialog, json!(options)).pick;
    if !options.multiple {
        paths.truncate(1);
    }
    (!paths.is_empty()).then_some(paths)
}

pub fn confirm(question: &Question) -> Result<bool> {
    Ok(ask("confirm", json!(question)).allow)
}

pub fn tell(warning: bool, _message: &str) {
    REFUSED.store(warning, Ordering::Relaxed);
}

fn ask(dialog: &str, mut request: Value) -> Answers {
    let Some(file) = env::var_os("FS_ACCESS_POLYFILL_ANSWERS") else {
        return Answers::default();
    };
    request["dialog"] = dialog.into();
    let mut log = file.clone();
    log.push(".log");
    let logged = OpenOptions::new()
        .append(true)
        .create(true)
        .open(log)
        .and_then(|mut log| writeln!(log, "{request}"));
    if logged.is_err() {
        return Answers::default();
    }
    fs::read(file)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}
