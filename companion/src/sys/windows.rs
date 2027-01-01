use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::process::CommandExt;
use std::path::{Component, Path, PathBuf, Prefix};
use std::process::{Command, Stdio};

use windows::Win32::Storage::FileSystem::{
    MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
    REPLACEFILE_IGNORE_MERGE_ERRORS, ReplaceFileW,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::SystemInformation::{ComputerNameDnsHostname, GetComputerNameExW};
use windows::Win32::UI::Shell::{
    FOLDERID_LocalAppData, FOLDERID_LocalAppDataLow, FOLDERID_ProgramData, FOLDERID_ProgramFiles,
    FOLDERID_ProgramFilesX86, FOLDERID_RoamingAppData, FOLDERID_System, FOLDERID_Windows,
    KF_FLAG_DONT_VERIFY, SHGetKnownFolderPath,
};
use windows::core::{GUID, PCWSTR, PWSTR};
use windows_registry::CURRENT_USER;

use crate::install::Roots;
use crate::{NAME, VERSION};

pub const EXE: &str = "fs-access-polyfill.exe";
pub const IGNORES_CASE: bool = true;
const OLD_SUFFIX: &str = ".old";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

// Paths

fn known_folder(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let path = SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY, None).ok()?;
        let copy = OsString::from_wide(path.as_wide());
        CoTaskMemFree(Some(path.0.cast()));
        Some(copy.into())
    }
}

pub fn folder_rules() -> Vec<(PathBuf, bool)> {
    let system = [
        FOLDERID_Windows,
        FOLDERID_ProgramFiles,
        FOLDERID_ProgramFilesX86,
        FOLDERID_ProgramData,
        FOLDERID_RoamingAppData,
        FOLDERID_LocalAppData,
        FOLDERID_LocalAppDataLow,
    ];
    system
        .iter()
        .filter_map(known_folder)
        .map(|folder| (folder, true))
        .collect()
}

/// Accepts `C:\…` and `\\server\share\…` only.
pub fn absolute(path: &str) -> Option<PathBuf> {
    let path = path.replace('/', "\\");
    let bytes = path.as_bytes();
    let drive = bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && &bytes[1..3] == b":\\";
    let share = path.starts_with(r"\\") && !path.starts_with(r"\\?") && !path.starts_with(r"\\.");
    if !(drive || share) || path.contains('\0') {
        return None;
    }
    // This resolves `..` and turns a name such as `C:\folder\NUL` into a device path.
    let absolute = std::path::absolute(path).ok()?;
    is_plain(&absolute).then_some(absolute)
}

/// True for a file on a drive or a share, without an alternate data stream.
pub fn is_plain(path: &Path) -> bool {
    let mut components = path.components();
    let Some(Component::Prefix(prefix)) = components.next() else {
        return false;
    };
    let prefix_ok = match prefix.kind() {
        Prefix::Disk(_) | Prefix::VerbatimDisk(_) => true,
        Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => {
            !is_way_around(&server.to_string_lossy(), &share.to_string_lossy())
        }
        _ => false,
    };
    prefix_ok && !components.any(|part| part.as_os_str().to_string_lossy().contains(':'))
}

/// A share of this PC, or a drive share such as `C$`, reaches refused folders by another name.
fn is_way_around(server: &str, share: &str) -> bool {
    let server = server.to_ascii_lowercase();
    let share = share.to_ascii_lowercase();
    let drive_share = share == "admin$" || (share.len() == 2 && share.ends_with('$'));
    let this_pc = server == "localhost"
        || server.starts_with("127.")
        || server == "0--1.ipv6-literal.net"
        || computer_name().is_some_and(|name| {
            server == name
                || server
                    .strip_prefix(&name)
                    .is_some_and(|rest| rest.starts_with('.'))
        });
    drive_share || this_pc
}

fn computer_name() -> Option<String> {
    let mut buffer = [0u16; 256];
    let mut length = buffer.len() as u32;
    unsafe {
        GetComputerNameExW(
            ComputerNameDnsHostname,
            Some(PWSTR(buffer.as_mut_ptr())),
            &mut length,
        )
        .ok()?;
    }
    Some(String::from_utf16_lossy(&buffer[..length as usize]).to_lowercase())
}

/// Some virtual drives can't tell the real path of a file.
pub fn cannot_resolve(error: &io::Error) -> bool {
    matches!(error.raw_os_error(), Some(1 | 50))
}

// Replacing a file

/// Sharing violation or lock violation.
pub fn is_locked(error: &io::Error) -> bool {
    matches!(error.raw_os_error(), Some(32 | 33))
}

/// Errors that can go away in a moment. 5 is access denied, and 1175 means that ReplaceFileW
/// could not remove the target.
pub fn is_busy(error: &io::Error) -> bool {
    is_locked(error) || matches!(error.raw_os_error(), Some(5 | 1175))
}

/// The permissions of the folder apply, as for any new file.
pub fn keep_private(_options: &mut OpenOptions) {}

/// Writes the mark of the web, which makes Windows and Office treat the file as a download.
/// ReplaceFileW keeps the streams of the target that the replacement doesn't have. So the new
/// mark replaces an old one, and other streams stay.
pub fn prepare(temporary: &Path, _target: &Path, origin: &str) -> io::Result<()> {
    let mut stream = temporary.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    // File systems without streams can't hold the mark.
    let _ = fs::write(
        stream,
        format!("[ZoneTransfer]\r\nZoneId=3\r\nHostUrl={origin}\r\n"),
    );
    Ok(())
}

/// Sets `keep` when the temporary file is the only copy left.
pub fn replace(temporary: &Path, target: &Path, keep: &mut bool) -> io::Result<()> {
    let wide = |path: &Path| -> Vec<u16> { path.as_os_str().encode_wide().chain([0]).collect() };
    let from = wide(temporary);
    let to = wide(target);
    let win32 = |error: windows::core::Error| io::Error::from_raw_os_error(error.code().0 & 0xFFFF);
    let replaced = match *keep {
        // An earlier call took the target away, so only the move is left.
        true => Err(io::Error::from_raw_os_error(1176)),
        false => unsafe {
            ReplaceFileW(
                PCWSTR(to.as_ptr()),
                PCWSTR(from.as_ptr()),
                PCWSTR::null(),
                REPLACEFILE_IGNORE_MERGE_ERRORS,
                None,
                None,
            )
            .map_err(win32)
        },
    };
    match replaced {
        // The file system lacks ReplaceFileW, as some cloud drives do. 1176 means that the
        // target is gone and the replacement could not take its name.
        Err(error) if matches!(error.raw_os_error(), Some(1 | 50 | 87 | 1176)) => {
            let moved = unsafe {
                MoveFileExW(
                    PCWSTR(from.as_ptr()),
                    PCWSTR(to.as_ptr()),
                    MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
                )
                .map_err(win32)
            };
            *keep = moved.is_err() && error.raw_os_error() == Some(1176);
            moved
        }
        other => other,
    }
}

// Installation

pub fn user_roots(manifest_name: &str) -> Option<Roots> {
    let folder = known_folder(&FOLDERID_LocalAppData)?
        .join("Programs")
        .join(NAME);
    let host = manifest_name.trim_end_matches(".json");
    Some(Roots {
        manifest: folder.join(manifest_name),
        folder,
        host_key: format!(r"Software\Mozilla\NativeMessagingHosts\{host}"),
        uninstall_key: format!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{NAME}"),
    })
}

pub fn register(roots: &Roots) -> io::Result<()> {
    let text = |path: &Path| path.to_string_lossy().into_owned();
    CURRENT_USER
        .create(&roots.host_key)?
        .set_string("", text(&roots.manifest))?;

    let exe = roots.exe();
    let entry = CURRENT_USER.create(&roots.uninstall_key)?;
    let command = format!("\"{}\" --uninstall", text(&exe));
    entry.set_string("DisplayName", NAME)?;
    entry.set_string("DisplayVersion", VERSION)?;
    entry.set_string("Publisher", "Klaster_1")?;
    entry.set_string("DisplayIcon", text(&exe))?;
    entry.set_string("InstallLocation", text(&roots.folder))?;
    entry.set_string("UninstallString", &command)?;
    entry.set_string("QuietUninstallString", format!("{command} --quiet"))?;
    entry.set_u32("NoModify", 1)?;
    entry.set_u32("NoRepair", 1)?;
    entry.set_u32("EstimatedSize", (fs::metadata(&exe)?.len() / 1024) as u32)?;
    Ok(())
}

pub fn unregister(roots: &Roots) -> io::Result<()> {
    for key in [&roots.host_key, &roots.uninstall_key] {
        if CURRENT_USER.open(key).is_ok() {
            CURRENT_USER.remove_tree(key)?;
        }
    }
    Ok(())
}

/// Firefox may run the old exe. Windows can rename a running exe, but not overwrite it.
pub fn place_exe(source: &Path, exe: &Path) -> io::Result<()> {
    let aside = (0..)
        .map(|number| exe.with_file_name(format!("{EXE}.{number}{OLD_SUFFIX}")))
        .find(|path| !path.exists())
        .ok_or_else(|| io::Error::other("There is no free name for the old program."))?;
    let moved = exe.exists();
    if moved {
        fs::rename(exe, &aside)?;
    }
    if let Err(error) = fs::copy(source, exe) {
        if moved {
            fs::rename(&aside, exe)?;
        }
        return Err(error);
    }
    // This fails while the old exe runs. A later start removes it.
    let _ = fs::remove_file(aside);
    Ok(())
}

pub fn remove_old_copies(folder: &Path) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let number = name
            .strip_prefix(EXE)
            .and_then(|rest| rest.strip_prefix('.'))
            .and_then(|rest| rest.strip_suffix(OLD_SUFFIX));
        if number.is_some_and(|n| n.parse::<u32>().is_ok()) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// A running exe can't delete itself, so a hidden command prompt does it after the exit. It
/// tries for about 30 seconds.
pub fn remove_running_exe(exe: &Path, folder: &Path) {
    let Some(system) = known_folder(&FOLDERID_System) else {
        return;
    };
    let ping = r"%SystemRoot%\System32\PING.EXE -n 2 127.0.0.1 >nul";
    let script = format!(
        r#"for /l %i in (1,1,30) do @if exist "%POLYFILL_EXE%" ({ping} & del /f /q "%POLYFILL_EXE%") else (rmdir "%POLYFILL_FOLDER%" 2>nul & exit)"#
    );
    // The paths go in as variables, so no character in them can act as a command.
    let _ = Command::new(system.join("cmd.exe"))
        .raw_arg(format!("/d /v:off /c {script}"))
        .env("POLYFILL_EXE", exe)
        .env("POLYFILL_FOLDER", folder)
        // A command prompt in the folder would keep it from removal.
        .current_dir(&system)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

#[cfg(test)]
fn test_key(roots: &Roots) -> &str {
    roots.host_key.trim_end_matches(r"\host")
}

#[cfg(test)]
pub fn test_roots(base: &Path, name: &str) -> Roots {
    // The characters that a command prompt treats specially.
    let folder = base.join("Fold & er %TEMP%");
    let key = format!(
        r"Software\fs-access-polyfill-test-{name}-{}",
        std::process::id()
    );
    Roots {
        manifest: folder.join("fs_access_polyfill.json"),
        folder,
        host_key: format!(r"{key}\host"),
        uninstall_key: format!(r"{key}\uninstall"),
    }
}

#[cfg(test)]
pub fn remove_test_roots(roots: &Roots) {
    let _ = CURRENT_USER.remove_tree(test_key(roots));
}

#[cfg(test)]
pub fn assert_registered(roots: &Roots) {
    let host = CURRENT_USER.open(&roots.host_key).unwrap();
    assert_eq!(
        host.get_string("").unwrap(),
        roots.manifest.to_str().unwrap()
    );
    let entry = CURRENT_USER.open(&roots.uninstall_key).unwrap();
    assert_eq!(entry.get_string("DisplayName").unwrap(), NAME);
    assert_eq!(entry.get_string("DisplayVersion").unwrap(), VERSION);
    let quiet = entry.get_string("QuietUninstallString").unwrap();
    assert!(quiet.ends_with("--uninstall --quiet"));
    assert_eq!(entry.get_u32("NoModify").unwrap(), 1);
}

#[cfg(test)]
mod tests {
    use std::process::Child;
    use std::time::{Duration, Instant};

    use super::*;

    #[test]
    fn refuses_other_names_for_local_files() {
        for path in [
            r"\file.txt",
            "C:file.txt",
            r"\\?\C:\file.txt",
            r"\\.\PhysicalDrive0",
            r"C:\dir\NUL",
            r"C:\file.txt:stream",
            r"C:\file.txt::$DATA",
            r"\\localhost\share\file.txt",
            r"\\127.0.0.1\share\file.txt",
            r"\\server\C$\file.txt",
        ] {
            assert!(absolute(path).is_none(), "{path}");
        }
        assert!(!is_way_around("server", "home$"));
        assert!(!is_way_around("wsl.localhost", "Ubuntu"));
    }

    #[test]
    fn refuses_system_and_application_folders() {
        let refused = |path: &str| crate::gate::check(path) == Err(crate::gate::REFUSED);
        let folder = |id| known_folder(id).unwrap().to_string_lossy().into_owned();
        for path in [
            format!(r"{}\win.ini", folder(&FOLDERID_Windows)),
            format!(r"{}\new.txt", folder(&FOLDERID_Windows).to_uppercase()),
            format!(r"{}\app\a.dll", folder(&FOLDERID_ProgramFiles)),
            format!(r"{}\a", folder(&FOLDERID_ProgramFilesX86)),
            format!(r"{}\a", folder(&FOLDERID_ProgramData)),
            format!(r"{}\a", folder(&FOLDERID_RoamingAppData)),
            format!(r"{}\missing\deeper\a", folder(&FOLDERID_LocalAppData)),
            format!(r"{}\a", folder(&FOLDERID_LocalAppDataLow)),
        ] {
            assert!(refused(&path), "{path}");
        }
    }

    #[test]
    fn judges_a_junction_by_its_target() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join(r"target\gate-junction");
        let link = folder.join("windows");
        let _ = fs::remove_dir(&link);
        fs::create_dir_all(&folder).unwrap();
        let windows = known_folder(&FOLDERID_Windows).unwrap();
        let status = Command::new("cmd")
            .args(["/d", "/c", "mklink", "/J"])
            .args([&link, &windows])
            .stdout(Stdio::null())
            .status()
            .unwrap();
        assert!(status.success());
        let result = crate::gate::check(link.join("win.ini").to_str().unwrap());
        fs::remove_dir(&link).unwrap();
        assert_eq!(result, Err(crate::gate::REFUSED));
    }

    /// A running program at `path`.
    fn run_at(path: &Path) -> Child {
        let system = known_folder(&FOLDERID_System).unwrap();
        fs::copy(system.join("PING.EXE"), path).unwrap();
        Command::new(path)
            .args(["-n", "60", "127.0.0.1"])
            .stdout(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .unwrap()
    }

    fn fresh_folder(name: &str) -> PathBuf {
        let base = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(name);
        let _ = fs::remove_dir_all(&base);
        let folder = base.join("Fold & er %TEMP%");
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn replaces_a_running_program() {
        let folder = fresh_folder("update-running");
        let exe = folder.join(EXE);
        let mut running = run_at(&exe);
        let source = std::env::current_exe().unwrap();
        place_exe(&source, &exe).unwrap();
        let old = folder.join(format!("{EXE}.0{OLD_SUFFIX}"));
        assert!(old.exists());
        assert_eq!(
            fs::metadata(&exe).unwrap().len(),
            fs::metadata(&source).unwrap().len()
        );
        running.kill().unwrap();
        running.wait().unwrap();
        remove_old_copies(&folder);
        assert!(!old.exists());
    }

    #[test]
    fn removes_a_program_after_it_ends() {
        let folder = fresh_folder("self-delete");
        let exe = folder.join(EXE);
        let mut running = run_at(&exe);
        remove_running_exe(&exe, &folder);
        std::thread::sleep(Duration::from_millis(500));
        assert!(exe.exists());
        running.kill().unwrap();
        running.wait().unwrap();
        let start = Instant::now();
        while folder.exists() {
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    #[test]
    fn finishes_a_replace_that_took_the_target_away() {
        let folder = fresh_folder("replace-half-done");
        let (temporary, target) = (folder.join("new.tmp"), folder.join("data.json"));
        fs::write(&temporary, "new").unwrap();
        let mut keep = true;
        replace(&temporary, &target, &mut keep).unwrap();
        assert!(!keep);
        assert_eq!(fs::read_to_string(&target).unwrap(), "new");
    }
}
