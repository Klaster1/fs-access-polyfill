//! Firefox starts this program to give web pages file pickers. A run without arguments, such as
//! a double click, installs it.

#![cfg_attr(not(test), windows_subsystem = "windows")]

#[cfg(all(feature = "scripted-dialogs", not(debug_assertions)))]
compile_error!("scripted-dialogs is for tests. A release build must show the real dialogs.");

mod dialogs;
mod error;
mod gate;
mod host;
mod install;
mod names;
mod protocol;
mod read;
mod sys;
#[cfg_attr(feature = "scripted-dialogs", path = "ui_scripted.rs")]
mod ui;
mod write;

use std::process::ExitCode;

const VERSION: &str = env!("APP_VERSION");
const EXTENSION_ID: &str = "{8957fa5e-1a0d-4850-9296-044a8d3d2c3f}";
const NAME: &str = "FS Access Polyfill";

#[derive(Debug, PartialEq)]
enum Mode {
    Host,
    Install { quiet: bool },
    Uninstall { quiet: bool },
}

/// Firefox passes the path of the native manifest and the extension id.
fn mode(args: &[String]) -> Option<Mode> {
    let quiet = args.iter().any(|arg| arg == "--quiet");
    let uninstall = args.iter().any(|arg| arg == "--uninstall");
    if args
        .iter()
        .all(|arg| arg == "--quiet" || arg == "--uninstall")
    {
        Some(match uninstall {
            true => Mode::Uninstall { quiet },
            false => Mode::Install { quiet },
        })
    } else {
        (args.len() == 2 && args[1] == EXTENSION_ID).then_some(Mode::Host)
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    match mode(&args) {
        Some(Mode::Host) => host::run(),
        Some(Mode::Install { quiet }) => install::run_install(quiet),
        Some(Mode::Uninstall { quiet }) => install::run_uninstall(quiet),
        None => ExitCode::from(2),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Option<Mode> {
        mode(&args.iter().map(|arg| arg.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn picks_the_mode_from_the_arguments() {
        assert_eq!(parse(&[]), Some(Mode::Install { quiet: false }));
        assert_eq!(parse(&["--quiet"]), Some(Mode::Install { quiet: true }));
        assert_eq!(
            parse(&["--uninstall", "--quiet"]),
            Some(Mode::Uninstall { quiet: true })
        );
        assert_eq!(parse(&["manifest.json", EXTENSION_ID]), Some(Mode::Host));
        assert_eq!(parse(&["manifest.json", "other@example.com"]), None);
        assert_eq!(parse(&["--help"]), None);
    }
}
