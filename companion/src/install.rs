//! Installs the program for the current user and removes it again.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::json;

use crate::{EXTENSION_ID, NAME, sys, ui};

const HOST: &str = "fs_access_polyfill";

/// Where an installation goes.
pub struct Roots {
    pub folder: PathBuf,
    /// The native manifest, which tells Firefox where the program is.
    pub manifest: PathBuf,
    /// A key under `HKEY_CURRENT_USER`.
    #[cfg(windows)]
    pub host_key: String,
    /// A key under `HKEY_CURRENT_USER`.
    #[cfg(windows)]
    pub uninstall_key: String,
}

impl Roots {
    fn of_this_user() -> io::Result<Self> {
        sys::user_roots(&format!("{HOST}.json"))
            .ok_or_else(|| io::Error::other("The system didn't give the folder for programs."))
    }

    pub fn exe(&self) -> PathBuf {
        self.folder.join(sys::EXE)
    }
}

pub fn run_install(quiet: bool) -> ExitCode {
    let result = Roots::of_this_user().and_then(|roots| install(&roots, &std::env::current_exe()?));
    report(
        quiet,
        result,
        "FS Access Polyfill is ready.",
        "FS Access Polyfill couldn't be installed.",
    )
}

pub fn run_uninstall(quiet: bool) -> ExitCode {
    let (result, running) = match Roots::of_this_user() {
        Ok(roots) => {
            // Asked before the removal, which can take the file away.
            let running = is_running_from(&roots.exe()).then_some(());
            let result = uninstall(&roots);
            (result, running.map(|()| roots))
        }
        Err(error) => (Err(error), None),
    };
    let code = report(
        quiet,
        result,
        "FS Access Polyfill is removed.",
        "FS Access Polyfill couldn't be removed.",
    );
    // This waits until the dialog is closed, because the removal needs this process to end.
    if let Some(roots) = running {
        sys::remove_running_exe(&roots.exe(), &roots.folder);
    }
    code
}

fn report(quiet: bool, result: io::Result<()>, done: &str, failed: &str) -> ExitCode {
    let (code, message) = match result {
        Ok(()) => (ExitCode::SUCCESS, done.to_string()),
        Err(error) => (ExitCode::FAILURE, format!("{failed} {error}")),
    };
    if !quiet {
        // For a run from a terminal, which may have no display. Windows has no output here.
        eprintln!("{message}");
        if code != ExitCode::SUCCESS {
            ui::tell(&message);
        }
    }
    code
}

fn install(roots: &Roots, source: &Path) -> io::Result<()> {
    let exe = roots.exe();
    fs::create_dir_all(&roots.folder)?;
    sys::remove_old_copies(&roots.folder);
    if !same_file(source, &exe) {
        sys::place_exe(source, &exe)?;
    }

    let content = json!({
        "name": HOST,
        "description": NAME,
        "path": exe,
        "type": "stdio",
        "allowed_extensions": [EXTENSION_ID],
    });
    if let Some(folder) = roots.manifest.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::write(&roots.manifest, format!("{content:#}\n"))?;
    sys::register(roots)
}

/// Removes only what `install` creates.
fn uninstall(roots: &Roots) -> io::Result<()> {
    sys::unregister(roots)?;
    match fs::remove_file(&roots.manifest) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    sys::remove_old_copies(&roots.folder);
    // Windows keeps a running exe. It goes after it ends.
    let _ = fs::remove_file(roots.exe());
    // This removes the folder only when it is empty.
    let _ = fs::remove_dir(&roots.folder);
    Ok(())
}

pub fn remove_old_copies() {
    let exe = std::env::current_exe().ok();
    if let Some(folder) = exe.as_deref().and_then(Path::parent) {
        sys::remove_old_copies(folder);
    }
}

/// Finishes an uninstall that happened while Firefox ran the installed program.
pub fn remove_if_uninstalled() {
    if let Ok(roots) = Roots::of_this_user()
        && is_running_from(&roots.exe())
        && matches!(roots.manifest.try_exists(), Ok(false))
    {
        sys::remove_running_exe(&roots.exe(), &roots.folder);
    }
}

fn is_running_from(exe: &Path) -> bool {
    std::env::current_exe().is_ok_and(|current| same_file(&current, exe))
}

fn same_file(first: &Path, second: &Path) -> bool {
    match (fs::canonicalize(first), fs::canonicalize(second)) {
        (Ok(first), Ok(second)) => first == second,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Sandbox(Roots);

    impl Sandbox {
        fn new(name: &str) -> Self {
            let base = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("target")
                .join(format!("install-{name}"));
            let _ = fs::remove_dir_all(&base);
            Self(sys::test_roots(&base, name))
        }
    }

    impl Drop for Sandbox {
        fn drop(&mut self) {
            let _ = sys::unregister(&self.0);
            sys::remove_test_roots(&self.0);
        }
    }

    #[test]
    fn installs_and_uninstalls() {
        let sandbox = Sandbox::new("full");
        let roots = &sandbox.0;
        let source = std::env::current_exe().unwrap();
        install(roots, &source).unwrap();
        // A second run from the installed exe must not copy it over itself.
        install(roots, &roots.exe()).unwrap();

        assert_eq!(
            fs::metadata(roots.exe()).unwrap().len(),
            fs::metadata(&source).unwrap().len()
        );
        let manifest: serde_json::Value =
            serde_json::from_slice(&fs::read(&roots.manifest).unwrap()).unwrap();
        assert_eq!(manifest["name"], HOST);
        assert_eq!(manifest["path"], roots.exe().to_str().unwrap());
        assert_eq!(manifest["allowed_extensions"], json!([EXTENSION_ID]));
        sys::assert_registered(roots);

        uninstall(roots).unwrap();
        assert!(!roots.folder.exists());
        assert!(!roots.manifest.exists());
        uninstall(roots).unwrap();
    }

    #[test]
    fn keeps_files_that_it_did_not_create() {
        let sandbox = Sandbox::new("foreign");
        let roots = &sandbox.0;
        install(roots, &std::env::current_exe().unwrap()).unwrap();
        let foreign = roots.folder.join("fs-access-polyfill.exe.mine.old");
        fs::write(&foreign, "").unwrap();
        uninstall(roots).unwrap();
        assert!(foreign.exists());
        assert!(!roots.exe().exists());
    }
}
