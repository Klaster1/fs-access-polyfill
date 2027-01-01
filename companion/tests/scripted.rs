//! The dialog requests, with a file that answers in place of the user.

#![cfg(feature = "scripted-dialogs")]

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use common::{EXE, Host, error, folder};
use serde_json::{Value, json};

struct Scripted {
    host: Host,
    answers: PathBuf,
}

impl Scripted {
    fn start(folder: &Path) -> Self {
        let answers = folder.join("answers.json");
        let mut command = Command::new(EXE);
        command.env("FS_ACCESS_POLYFILL_ANSWERS", &answers);
        Self {
            host: Host::spawn(&mut command),
            answers,
        }
    }

    fn ask(&mut self, answers: Value, request: Value) -> Value {
        fs::write(&self.answers, answers.to_string()).unwrap();
        self.host.request(request)
    }

    fn log(&self) -> Vec<Value> {
        let log = fs::read_to_string(self.answers.with_extension("json.log")).unwrap();
        log.lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }
}

#[test]
fn creates_the_file_that_the_save_picker_returns() {
    let folder = folder("scripted-save");
    let path = folder.join("new.json");
    let mut scripted = Scripted::start(&folder);
    let request = json!({
        "id": 1, "op": "pickSave", "suggestedName": "a/b<.lnk",
        "types": [{ "description": "Data", "extensions": [".json", "*.exe"] }],
        "excludeAcceptAllOption": false, "startIn": { "path": folder.join("x.json") },
    });
    let reply = scripted.ask(json!({ "pick": [path] }), request.clone());
    assert_eq!(
        reply["result"]["files"],
        json!([{ "path": path, "name": "new.json" }])
    );
    assert_eq!(fs::read(&path).unwrap(), b"");
    assert_eq!(
        scripted.log()[0],
        json!({
            "dialog": "save", "multiple": false, "fileName": "b.download", "directory": folder,
            "filters": [
                { "name": "Data", "extensions": ["json"] },
                { "name": "All files", "extensions": ["*"] },
            ],
        })
    );

    assert_eq!(error(&scripted.ask(json!({}), request)), "AbortError");
}

#[test]
fn opens_several_files_and_refuses_protected_ones() {
    let folder = folder("scripted-open");
    let (a, b) = (folder.join("a.txt"), folder.join("b.txt"));
    fs::write(&a, "a").unwrap();
    fs::write(&b, "b").unwrap();
    let mut scripted = Scripted::start(&folder);
    let open = |multiple: bool| {
        json!({ "id": 1, "op": "pickOpen", "types": [], "excludeAcceptAllOption": false,
                "multiple": multiple })
    };
    let reply = scripted.ask(json!({ "pick": [a, b] }), open(true));
    assert_eq!(reply["result"]["files"][1]["name"], "b.txt");
    let reply = scripted.ask(json!({ "pick": [a, b] }), open(false));
    assert_eq!(reply["result"]["files"].as_array().unwrap().len(), 1);

    let secret = dirs::home_dir().unwrap().join(".ssh/id_ed25519");
    let reply = scripted.ask(json!({ "pick": [secret] }), open(false));
    assert_eq!(error(&reply), "AbortError");
    let reply = scripted.ask(json!({ "pick": [folder.join("missing")] }), open(false));
    assert_eq!(error(&reply), "NotFoundError");
}

#[test]
fn asks_before_a_page_uses_a_file() {
    let mut scripted = Scripted::start(&folder("scripted-confirm"));
    let confirm = |mode: &str| {
        json!({ "id": 1, "op": "confirm", "origin": "https://app.test", "name": "a\u{202e}.txt",
                "mode": mode })
    };
    let reply = scripted.ask(json!({ "allow": true }), confirm("read"));
    assert_eq!(reply["result"]["allowed"], true);
    let reply = scripted.ask(json!({}), confirm("readwrite"));
    assert_eq!(reply["result"]["allowed"], false);
    let messages: Vec<Value> = scripted
        .log()
        .iter()
        .map(|line| line["message"].clone())
        .collect();
    assert_eq!(
        messages,
        [
            "Let https://app.test open a.txt?",
            "Let https://app.test save changes to a.txt?"
        ]
    );
}
