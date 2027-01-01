use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::NAME;
use crate::install::Roots;

/// The default file system of macOS ignores case.
pub const IGNORES_CASE: bool = true;

pub fn folder_rules() -> Vec<(PathBuf, bool)> {
    let system = [
        "/System",
        "/Library",
        "/usr",
        "/bin",
        "/sbin",
        "/etc",
        "/private/etc",
        "/Applications",
    ];
    let mut rules: Vec<(PathBuf, bool)> = system.map(|folder| (folder.into(), true)).into();
    if let Some(library) = dirs::home_dir().map(|home| home.join("Library")) {
        // iCloud Drive, Dropbox and Google Drive keep the user's files here.
        rules.push((library.join("CloudStorage"), false));
        rules.push((library.join("Mobile Documents"), false));
        rules.push((library, true));
    }
    rules
}

/// Copies what belongs to the target, then marks the file as a download, as Chrome does.
pub fn prepare(temporary: &Path, target: &Path, _origin: &str) -> io::Result<()> {
    super::copy_mode(temporary, target)?;
    // Some file systems have no extended attributes.
    for name in xattr::list(target).into_iter().flatten() {
        if let Ok(Some(value)) = xattr::get(target, &name) {
            let _ = xattr::set(temporary, &name, &value);
        }
    }
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let quarantine = format!("0081;{:08x};{NAME};", time.as_secs());
    let _ = xattr::set(temporary, "com.apple.quarantine", quarantine.as_bytes());
    Ok(())
}

pub fn user_roots(manifest_name: &str) -> Option<Roots> {
    let support = dirs::home_dir()?.join("Library/Application Support");
    Some(Roots {
        folder: support.join(NAME),
        manifest: support
            .join("Mozilla/NativeMessagingHosts")
            .join(manifest_name),
    })
}
