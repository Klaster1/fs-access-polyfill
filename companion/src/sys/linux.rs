use std::io;
use std::path::{Path, PathBuf};

use crate::install::Roots;

pub const IGNORES_CASE: bool = false;

pub fn folder_rules() -> Vec<(PathBuf, bool)> {
    let system = [
        "/etc", "/usr", "/bin", "/sbin", "/lib", "/lib32", "/lib64", "/libx32", "/boot", "/dev",
        "/proc", "/sys", "/var",
    ];
    let mut rules: Vec<(PathBuf, bool)> = system.map(|folder| (folder.into(), true)).into();
    if let Some(home) = dirs::home_dir() {
        rules.push((home.join(".config"), true));
        rules.push((home.join(".local/share"), true));
        // The browser profiles, saved passwords included, of the usual, Flatpak and Snap Firefox.
        let profiles = [".mozilla", ".var", ".snap", "snap"];
        rules.extend(profiles.map(|name| (home.join(name), true)));
        // Some systems keep the home folders in /var.
        rules.push((home, false));
    }
    // The user can move these two.
    rules.extend([dirs::config_dir(), dirs::data_dir()].map(|f| (f.unwrap_or_default(), true)));
    rules.retain(|(folder, _)| folder.is_absolute());
    rules
}

/// Linux has no mark of the web.
pub fn prepare(temporary: &Path, target: &Path, _origin: &str) -> io::Result<()> {
    super::copy_mode(temporary, target)
}

pub fn user_roots(manifest_name: &str) -> Option<Roots> {
    let home = dirs::home_dir()?;
    Some(Roots {
        folder: home.join(".local/share/fs-access-polyfill"),
        manifest: home
            .join(".mozilla/native-messaging-hosts")
            .join(manifest_name),
    })
}

#[cfg(test)]
mod tests {
    use crate::gate;

    #[test]
    fn refuses_system_settings_and_browser_profiles() {
        let refused = |path: &str| gate::check(path) == Err(gate::REFUSED);
        for path in [
            "/etc/passwd",
            "/proc/self/environ",
            "/var/tmp/a",
            "/usr/bin/env",
        ] {
            assert!(refused(path), "{path}");
        }
        let home = dirs::home_dir().unwrap();
        for path in [
            ".config/a",
            ".local/share/a",
            ".mozilla/firefox/x.default/logins.json",
            ".var/app/org.mozilla.firefox/a",
            ".snap/a",
            "snap/firefox/common/.mozilla/a",
        ] {
            assert!(refused(home.join(path).to_str().unwrap()), "{path}");
        }
        assert!(!refused(home.join("snapshots/a").to_str().unwrap()));
    }
}
