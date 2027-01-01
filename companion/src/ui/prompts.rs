//! The questions and messages of Linux, which Zenity or KDialog shows. rfd can't do this: it
//! knows Zenity only, which a KDE desktop often lacks, and it can't choose the default button.

use std::io;
use std::process::{Command, Stdio};

use crate::error::Error;

pub const NO_PROGRAM: Error = Error::new(
    "InvalidStateError",
    "Install Zenity or KDialog, so FS Access Polyfill can ask you.",
);

#[derive(Debug, PartialEq)]
pub struct Prompt {
    pub program: &'static str,
    pub arguments: Vec<String>,
    /// The exit code that means yes. Closing the window never gives it.
    pub yes: i32,
}

/// "Don't allow" is the default button.
pub fn question(title: &str, message: &str) -> [Prompt; 2] {
    [
        Prompt {
            program: "zenity",
            arguments: vec![
                "--question".into(),
                "--no-markup".into(),
                "--default-cancel".into(),
                "--ok-label=Allow".into(),
                "--cancel-label=Don't allow".into(),
                format!("--title={title}"),
                format!("--text={}", plain_for_zenity(message)),
            ],
            yes: 0,
        },
        // KDialog makes the "yes" button the default, so "yes" is the refusal here. "no" exits
        // with 1, and closing the window exits with 2.
        Prompt {
            program: "kdialog",
            arguments: vec![
                "--title".into(),
                title.into(),
                "--yes-label".into(),
                "Don't allow".into(),
                "--no-label".into(),
                "Allow".into(),
                "--warningyesno".into(),
                plain_for_kdialog(message),
            ],
            yes: 1,
        },
    ]
}

pub fn message(warning: bool, title: &str, message: &str) -> [Prompt; 2] {
    let (zenity, kdialog) = match warning {
        true => ("--warning", "--sorry"),
        false => ("--info", "--msgbox"),
    };
    [
        Prompt {
            program: "zenity",
            arguments: vec![
                zenity.into(),
                "--no-markup".into(),
                format!("--title={title}"),
                format!("--text={}", plain_for_zenity(message)),
            ],
            yes: 0,
        },
        Prompt {
            program: "kdialog",
            arguments: vec![
                "--title".into(),
                title.into(),
                kdialog.into(),
                plain_for_kdialog(message),
            ],
            yes: 0,
        },
    ]
}

/// Zenity reads backslash escapes in the text.
fn plain_for_zenity(text: &str) -> String {
    text.replace('\\', r"\\")
}

/// KDialog reads backslash escapes, and then shows the text as rich text when it looks like it.
/// So this always makes it rich text, with everything escaped.
fn plain_for_kdialog(text: &str) -> String {
    let escaped = text
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('\\', r"\\");
    format!("<qt><span style='white-space:pre-wrap'>{escaped}</span></qt>")
}

/// Runs the first program that exists. Returns whether the user said yes, or `None` when there is
/// no program to ask with.
pub fn ask(prompts: &[Prompt]) -> Option<bool> {
    for prompt in prompts {
        // The output of this program is the pipe to Firefox, so the dialog must not write to it.
        let status = Command::new(prompt.program)
            .args(&prompt.arguments)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .status();
        match status {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            status => {
                return Some(status.is_ok_and(|status| status.code() == Some(prompt.yes)));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_the_questions() {
        let [zenity, kdialog] = question("T", r"Let https://a.test open <b>x & \n?");
        assert_eq!((zenity.program, zenity.yes), ("zenity", 0));
        assert_eq!(
            zenity.arguments,
            [
                "--question",
                "--no-markup",
                "--default-cancel",
                "--ok-label=Allow",
                "--cancel-label=Don't allow",
                "--title=T",
                r"--text=Let https://a.test open <b>x & \\n?",
            ]
        );
        assert_eq!((kdialog.program, kdialog.yes), ("kdialog", 1));
        assert_eq!(
            kdialog.arguments,
            [
                "--title",
                "T",
                "--yes-label",
                "Don't allow",
                "--no-label",
                "Allow",
                "--warningyesno",
                r"<qt><span style='white-space:pre-wrap'>Let https://a.test open &lt;b&gt;x &amp; \\n?</span></qt>",
            ]
        );
    }

    #[test]
    fn builds_the_messages() {
        let [zenity, kdialog] = message(true, "T", "text");
        assert_eq!(zenity.arguments[0], "--warning");
        assert_eq!(kdialog.arguments[2], "--sorry");
        let [zenity, kdialog] = message(false, "T", "text");
        assert_eq!(zenity.arguments[0], "--info");
        assert_eq!(kdialog.arguments[2], "--msgbox");
    }

    #[test]
    fn takes_the_first_program_that_exists() {
        let prompt = |program, yes| Prompt {
            program,
            arguments: vec!["--version".into()],
            yes,
        };
        let missing = "no-such-dialog-program";
        assert_eq!(ask(&[prompt(missing, 0), prompt("rustc", 0)]), Some(true));
        assert_eq!(ask(&[prompt("rustc", 1), prompt(missing, 0)]), Some(false));
        assert_eq!(ask(&[prompt(missing, 0)]), None);
        assert!(NO_PROGRAM.message.contains("Zenity or KDialog"));
    }
}
