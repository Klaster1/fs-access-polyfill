//! Shared by macOS and Linux.

use std::fs::{self, OpenOptions};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};

use crate::install::Roots;

pub const EXE: &str = "fs-access-polyfill";

/// Refuses `..`, which no dialog returns and which means something else behind a link.
pub fn absolute(path: &str) -> Option<PathBuf> {
    let path = Path::new(path);
    let goes_up = path.components().any(|part| part == Component::ParentDir);
    (path.is_absolute() && !goes_up && !path.as_os_str().as_bytes().contains(&0))
        .then(|| path.to_path_buf())
}

pub fn is_plain(path: &Path) -> bool {
    path.is_absolute()
}

pub fn cannot_resolve(_error: &io::Error) -> bool {
    false
}

/// `ErrorKind` already tells these apart on Unix.
pub fn is_locked(_error: &io::Error) -> bool {
    false
}

pub fn is_busy(_error: &io::Error) -> bool {
    false
}

/// The temporary file gets the mode of its target later. Until then only the user reads it.
pub fn keep_private(options: &mut OpenOptions) {
    options.mode(0o600);
}

pub fn copy_mode(temporary: &Path, target: &Path) -> io::Result<()> {
    fs::set_permissions(temporary, fs::metadata(target)?.permissions())
}

pub fn replace(temporary: &Path, target: &Path, _keep: &mut bool) -> io::Result<()> {
    fs::rename(temporary, target)
}

/// A rename replaces the exe in one step, also while it runs.
pub fn place_exe(source: &Path, exe: &Path) -> io::Result<()> {
    let new = exe.with_extension("new");
    let placed = fs::copy(source, &new)
        .and_then(|_| fs::set_permissions(&new, fs::Permissions::from_mode(0o755)))
        .and_then(|()| fs::rename(&new, exe));
    if placed.is_err() {
        let _ = fs::remove_file(new);
    }
    placed
}

pub fn remove_old_copies(_folder: &Path) {}

pub fn remove_running_exe(exe: &Path, folder: &Path) {
    let _ = fs::remove_file(exe);
    let _ = fs::remove_dir(folder);
}

/// Firefox finds the manifest by its folder, so there is nothing else to register.
pub fn register(_roots: &Roots) -> io::Result<()> {
    Ok(())
}

pub fn unregister(_roots: &Roots) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
pub fn test_roots(base: &Path, _name: &str) -> Roots {
    Roots {
        folder: base.join("program"),
        manifest: base.join("hosts").join("fs_access_polyfill.json"),
    }
}

#[cfg(test)]
pub fn remove_test_roots(_roots: &Roots) {}

#[cfg(test)]
pub fn assert_registered(roots: &Roots) {
    let mode = fs::metadata(roots.exe()).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o755);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn judges_a_link_by_its_target() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/gate-link");
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        let link = folder.join("ssh");
        std::os::unix::fs::symlink(dirs::home_dir().unwrap().join(".ssh/missing"), &link).unwrap();
        let result = crate::gate::check(link.to_str().unwrap());
        assert_eq!(result, Err(crate::gate::REFUSED));
    }
}
