//! Decides which paths a page may reach.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::LazyLock;

use crate::error::{Action, Error, Result};
use crate::sys;

pub const REFUSED: Error = Error::new(
    "NotAllowedError",
    "FS Access Polyfill can't open files in that folder.",
);

/// A folder, and whether its files are refused. The deepest folder around a path decides.
type Rule = (PathBuf, bool);

static RULES: LazyLock<Vec<Rule>> = LazyLock::new(|| {
    let mut rules = sys::folder_rules();
    if let Some(home) = dirs::home_dir() {
        // Folders and files with keys, tokens or passwords.
        let secrets = [
            ".aws",
            ".azure",
            ".cargo/credentials",
            ".cargo/credentials.toml",
            ".config",
            ".docker",
            ".git-credentials",
            ".gnupg",
            ".kube",
            ".librewolf",
            ".mozilla",
            ".netrc",
            "_netrc",
            ".npmrc",
            ".password-store",
            ".pki",
            ".pypirc",
            ".ssh",
            ".thunderbird",
            ".waterfox",
        ];
        rules.extend(secrets.map(|name| (home.join(name), true)));
    }
    // A folder that is a link counts at both places.
    let targets: Vec<Rule> = rules
        .iter()
        .filter_map(|(folder, refused)| Some((resolve(folder, 0).ok()?, *refused)))
        .collect();
    rules.extend(targets);
    rules
});

/// Returns the real location of `path`, which may not exist yet. Links are followed.
pub fn check(path: &str) -> Result<PathBuf> {
    let absolute = sys::absolute(path).ok_or(REFUSED)?;
    let real = resolve(&absolute, 0).map_err(|error| Error::from_io(&error, Action::Read))?;
    // A link can point at a stream or a device, so the result is checked too.
    if !sys::is_plain(&real) || is_refused(&real, &RULES) {
        return Err(REFUSED);
    }
    Ok(real)
}

fn resolve(path: &Path, links: u32) -> io::Result<PathBuf> {
    let error = match fs::canonicalize(path) {
        Ok(real) => return Ok(real),
        Err(error) => error,
    };
    if sys::cannot_resolve(&error) {
        return Ok(path.to_path_buf());
    }
    if error.kind() != io::ErrorKind::NotFound {
        return Err(error);
    }
    // A link to a missing file still decides where a write goes.
    if let Ok(target) = fs::read_link(path) {
        if links == 16 {
            return Err(error);
        }
        let folder = path.parent().unwrap_or(path);
        return resolve(&std::path::absolute(folder.join(target))?, links + 1);
    }
    match (path.parent(), path.file_name()) {
        (Some(folder), Some(name)) => Ok(resolve(folder, links)?.join(name)),
        _ => Err(error),
    }
}

fn is_refused(path: &Path, rules: &[Rule]) -> bool {
    let path = parts(path);
    rules
        .iter()
        .map(|(folder, refused)| (parts(folder), *refused))
        .filter(|(folder, _)| path.starts_with(folder))
        .max_by_key(|(folder, _)| folder.len())
        .is_some_and(|(_, refused)| refused)
}

/// The names along a path, in a form that compares equal for equal places.
fn parts(path: &Path) -> Vec<String> {
    path.components()
        .map(|component| {
            let text = match component {
                // `\\?\C:` and `C:` name the same drive.
                Component::Prefix(prefix) => match prefix.kind() {
                    Prefix::Disk(drive) | Prefix::VerbatimDisk(drive) => {
                        format!("{}:", drive as char)
                    }
                    Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => format!(
                        r"\\{}\{}",
                        server.to_string_lossy(),
                        share.to_string_lossy()
                    ),
                    _ => prefix.as_os_str().to_string_lossy().into_owned(),
                },
                other => other.as_os_str().to_string_lossy().into_owned(),
            };
            match sys::IGNORES_CASE {
                true => text.to_lowercase(),
                false => text,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home() -> PathBuf {
        dirs::home_dir().unwrap()
    }

    fn refused(path: impl AsRef<Path>) -> bool {
        check(path.as_ref().to_str().unwrap()) == Err(REFUSED)
    }

    #[test]
    fn refuses_relative_paths() {
        for path in ["file.txt", "../file.txt", "", "a\0b"] {
            assert!(refused(path), "{path}");
        }
    }

    #[test]
    fn refuses_credential_folders() {
        for path in [
            ".ssh/id_ed25519",
            ".aws/credentials",
            "x/../.kube/config",
            ".docker/a",
            ".config/gh/hosts.yml",
            ".netrc",
            ".cargo/credentials.toml",
        ] {
            assert!(refused(home().join(path)), "{path}");
        }
        assert!(!refused(home().join(".sshfoo/a")));
    }

    #[test]
    fn accepts_new_and_existing_files_elsewhere() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"));
        assert!(!refused(folder.join("Cargo.toml")));
        assert!(!refused(folder.join("no/such/file.txt")));
    }

    #[test]
    fn the_deepest_folder_decides() {
        let rule = |folder: &str, refused| (PathBuf::from(folder), refused);
        let rules = [
            rule("/a", true),
            rule("/a/open", false),
            rule("/a/open/shut", true),
        ];
        assert!(is_refused(Path::new("/a/file"), &rules));
        assert!(!is_refused(Path::new("/a/open/file"), &rules));
        assert!(is_refused(Path::new("/a/open/shut/file"), &rules));
        assert!(!is_refused(Path::new("/b/file"), &rules));
    }
}
