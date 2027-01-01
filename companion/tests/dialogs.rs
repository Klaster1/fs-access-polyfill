//! The real dialogs of Windows, on a desktop that the user doesn't see.

#![cfg(all(windows, not(feature = "scripted-dialogs")))]

mod common;

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;

use base64::{Engine, engine::general_purpose::STANDARD};
use common::{EXE, EXTENSION_ID, error, folder, frame, messages, next, wait};
use serde_json::{Value, json};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// The companion on a hidden desktop. The helper's output has the dialogs, and its errors have
/// the companion's messages.
struct Desktop {
    helper: Child,
    input: ChildStdin,
    dialogs: Receiver<Value>,
    replies: Receiver<Value>,
}

impl Desktop {
    fn start() -> Self {
        let helper = Path::new(EXE)
            .parent()
            .unwrap()
            .join("examples/hidden_desktop.exe");
        let mut helper = Command::new(helper)
            .args([EXE, "manifest.json", EXTENSION_ID])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .expect("cargo test builds the helper");
        let input = helper.stdin.take().unwrap();
        let replies = messages(helper.stderr.take().unwrap());
        let (sender, dialogs) = mpsc::channel();
        let output = BufReader::new(helper.stdout.take().unwrap());
        thread::spawn(move || {
            for line in output.lines().map_while(Result::ok) {
                let _ = sender.send(serde_json::from_str(&line).unwrap());
            }
        });
        Self {
            helper,
            input,
            dialogs,
            replies,
        }
    }

    fn command(&mut self, command: Value) {
        writeln!(self.input, "{command}").unwrap();
    }

    fn send(&mut self, message: Value) {
        let frame = frame(message.to_string().as_bytes());
        self.command(json!({ "stdin": STANDARD.encode(frame) }));
    }

    /// Answers the next dialog and returns what it showed.
    fn answer(&mut self, answer: Value) -> Value {
        self.command(answer);
        let dialog = next(&self.dialogs);
        assert_eq!(dialog["error"], Value::Null);
        assert!(dialog["title"].is_string());
        dialog
    }

    fn reply(&self) -> Value {
        next(&self.replies)
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        // The helper's job object ends the companion too.
        let _ = self.helper.kill();
        let _ = self.helper.wait();
    }
}

fn texts(dialog: &Value) -> Vec<&str> {
    let texts = dialog["texts"].as_array().unwrap();
    texts.iter().map(|text| text.as_str().unwrap()).collect()
}

fn has(dialog: &Value, part: &str) -> bool {
    texts(dialog).iter().any(|text| text.contains(part))
}

fn pick(op: &str, folder: &Path, extra: Value) -> Value {
    let mut request = json!({
        "id": op, "op": op, "excludeAcceptAllOption": false,
        "types": [{ "description": "Data", "extensions": [".json", ".*;*.exe"] }],
        "startIn": { "path": folder },
    });
    request
        .as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    request
}

#[test]
fn picks_a_file_to_open_and_refuses_protected_folders() {
    let folder = folder("dialog-open");
    let path = folder.join("data.json");
    fs::write(&path, "{}").unwrap();
    let mut desktop = Desktop::start();
    desktop.send(pick("pickOpen", &folder, json!({})));
    let picker = desktop.answer(json!({ "answer": "file", "path": r"C:\Windows\win.ini" }));
    assert!(has(&picker, "Data"), "{picker}");
    assert!(has(&picker, "All"), "{picker}");
    assert!(!has(&picker, "exe"), "{picker}");

    let refusal = desktop.answer(json!({ "answer": "button", "text": "OK" }));
    assert!(
        has(&refusal, "can't open files in that folder"),
        "{refusal}"
    );

    // The picker comes back.
    desktop.answer(json!({ "answer": "file", "path": path }));
    assert_eq!(
        desktop.reply()["result"]["files"],
        json!([{ "path": path, "name": "data.json" }])
    );
}

#[test]
fn picks_several_files() {
    let folder = folder("dialog-multiple");
    let (a, b) = (folder.join("a.json"), folder.join("b.json"));
    fs::write(&a, "").unwrap();
    fs::write(&b, "").unwrap();
    let mut desktop = Desktop::start();
    desktop.send(pick("pickOpen", &folder, json!({ "multiple": true })));
    let quoted = format!("\"{}\" \"{}\"", a.display(), b.display());
    desktop.answer(json!({ "answer": "file", "path": quoted }));
    let reply = desktop.reply();
    assert_eq!(reply["result"]["files"].as_array().unwrap().len(), 2);
}

#[test]
fn saves_over_a_file_after_a_question_and_leaves_it_empty() {
    let folder = folder("dialog-save");
    let path = folder.join("old.json");
    fs::write(&path, "old").unwrap();
    let mut desktop = Desktop::start();
    let request = pick(
        "pickSave",
        &folder,
        json!({ "suggestedName": "x/na<me.lnk" }),
    );
    desktop.send(request.clone());
    let screenshot = folder.join("save.png");
    let picker =
        desktop.answer(json!({ "answer": "file", "path": path, "screenshot": screenshot }));
    // Windows hides the ".json" that it adds when Explorer hides known extensions.
    let name = picker["name"].as_str().unwrap();
    assert_eq!(name.trim_end_matches(".json"), "name.download");
    assert!(fs::metadata(screenshot).unwrap().len() > 1000);
    assert_eq!(desktop.reply()["result"]["files"][0]["name"], "old.json");
    assert_eq!(fs::read(&path).unwrap(), b"");

    // A new name gets the extension of the first type.
    desktop.send(request.clone());
    desktop.answer(json!({ "answer": "file", "path": folder.join("new") }));
    assert_eq!(desktop.reply()["result"]["files"][0]["name"], "new.json");
    assert!(folder.join("new.json").exists());

    desktop.send(request);
    desktop.answer(json!({ "answer": "cancel" }));
    assert_eq!(error(&desktop.reply()), "AbortError");
}

#[test]
fn asks_before_a_page_uses_a_file() {
    let mut desktop = Desktop::start();
    let confirm = |mode: &str| {
        json!({ "id": mode, "op": "confirm", "origin": "https://app.test",
                "name": "<a href=\"x\">a</a>\u{202e}.txt", "mode": mode })
    };
    for (answer, allowed) in [
        (json!({ "answer": "button", "text": "Allow" }), true),
        (json!({ "answer": "button", "text": "Don't allow" }), false),
        (json!({ "answer": "cancel" }), false),
    ] {
        desktop.send(confirm("readwrite"));
        let question = desktop.answer(answer);
        // The markup shows as typed.
        let text = "Let https://app.test save changes to <a href=\"x\">a</a>.txt?";
        assert!(has(&question, text), "{question}");
        assert_eq!(question["title"], "FS Access Polyfill");
        assert_eq!(question["default"], "Don't allow", "{question}");
        assert_eq!(desktop.reply()["result"]["allowed"], allowed);
    }
    desktop.send(confirm("read"));
    let question = desktop.answer(json!({ "answer": "cancel" }));
    assert!(has(&question, "Let https://app.test open "), "{question}");
}

#[test]
fn works_on_files_while_a_dialog_is_open() {
    let folder = folder("dialog-busy");
    let path = folder.join("a.json");
    fs::write(&path, "{}").unwrap();
    let mut desktop = Desktop::start();
    desktop.send(pick("pickOpen", &folder, json!({})));
    desktop.send(
        json!({ "id": "confirm", "op": "confirm", "origin": "o", "name": "n",
                         "mode": "read" }),
    );
    desktop.send(json!({ "id": "read", "op": "read", "path": path }));
    assert_eq!(desktop.reply()["data"], "e30=");
    assert_eq!(desktop.reply()["id"], "read");
    // The question waits for the picker.
    desktop.answer(json!({ "answer": "cancel" }));
    assert_eq!(desktop.reply()["id"], "pickOpen");
    desktop.answer(json!({ "answer": "cancel" }));
    assert_eq!(desktop.reply()["id"], "confirm");
}

#[test]
fn ends_when_the_input_closes_while_a_dialog_is_open() {
    let mut desktop = Desktop::start();
    desktop.send(json!({ "id": 1, "op": "confirm", "origin": "o", "name": "n", "mode": "read" }));
    desktop.command(json!({ "stdin": null }));
    assert!(wait(&mut desktop.helper).success());
}
