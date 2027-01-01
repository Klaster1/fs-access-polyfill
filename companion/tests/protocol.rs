//! The built program, driven through its pipes. No request here opens a dialog.

mod common;

use std::fs;
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use common::{EXE, Host, error, folder, names};
use serde_json::json;

#[test]
fn says_hello() {
    let mut host = Host::start();
    let reply = host.request(json!({ "id": 1, "op": "hello" }));
    let package: serde_json::Value =
        serde_json::from_str(include_str!("../../package.json")).unwrap();
    assert_eq!(
        reply,
        json!({ "id": 1, "result": { "version": package["version"], "protocol": 1 } })
    );
    host.close();
}

#[test]
fn refuses_another_extension() {
    let status = Command::new(EXE)
        .args(["manifest.json", "other@example.com"])
        .stdin(Stdio::null())
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(2));
}

#[test]
fn reads_a_file() {
    let path = folder("read").join("data.json");
    fs::write(&path, "[1]").unwrap();
    let mut host = Host::start();
    let (content, chunks, reply) = host.read(&path);
    assert_eq!((content.as_slice(), chunks), (&b"[1]"[..], 1));
    assert_eq!(reply["result"]["type"], "application/json");
    let modified = fs::metadata(&path).unwrap().modified().unwrap();
    let modified = modified.duration_since(std::time::UNIX_EPOCH).unwrap();
    assert_eq!(reply["result"]["lastModified"], modified.as_millis() as u64);
    host.close();
}

#[test]
fn reads_a_large_file_in_chunks() {
    let path = folder("read-large").join("large.bin");
    let data: Vec<u8> = (0..5_000_000u32).map(|i| (i % 251) as u8).collect();
    fs::write(&path, &data).unwrap();
    let mut host = Host::start();
    let (content, chunks, reply) = host.read(&path);
    assert_eq!(content, data);
    assert_eq!(chunks, 10);
    assert!(reply["result"].is_object());
    host.close();
}

#[test]
fn reports_missing_and_refused_files() {
    let folder = folder("refused");
    let mut host = Host::start();
    let (_, _, reply) = host.read(&folder.join("missing"));
    assert_eq!(error(&reply), "NotFoundError");
    assert!(!reply.to_string().contains("refused"), "a path leaked");
    let secret = dirs::home_dir().unwrap().join(".ssh/id_ed25519");
    let (_, _, reply) = host.read(&secret);
    assert_eq!(error(&reply), "NotAllowedError");
    assert_eq!(error(&host.write(&secret, b"x")), "NotAllowedError");
    let system = if cfg!(windows) {
        r"C:\Windows\win.ini"
    } else {
        "/etc/hosts"
    };
    let (_, _, reply) = host.read(system.as_ref());
    assert_eq!(error(&reply), "NotAllowedError");
    host.close();
}

#[test]
fn replaces_a_file() {
    let folder = folder("write");
    let path = folder.join("data.txt");
    fs::write(&path, "old").unwrap();
    let mut host = Host::start();
    assert_eq!(host.write(&path, b"new"), json!({ "id": 1, "result": {} }));
    assert_eq!(fs::read(&path).unwrap(), b"new");
    assert_eq!(names(&folder), ["data.txt"]);
    host.close();
}

#[test]
fn collects_the_chunks_of_a_write() {
    let folder = folder("write-chunks");
    let path = folder.join("data.txt");
    fs::write(&path, "old").unwrap();
    let mut host = Host::start();
    host.write_chunk(5, &path, b"one ", false);
    host.write_chunk(5, &path, b"two ", false);
    // A read in between still gets the old content.
    assert_eq!(host.read(&path).0, b"old");
    host.write_chunk(5, &path, b"three", true);
    assert_eq!(host.next(), json!({ "id": 5, "result": {} }));
    assert_eq!(fs::read(&path).unwrap(), b"one two three");
    assert_eq!(names(&folder), ["data.txt"]);
    host.close();
}

#[test]
fn creates_nothing_for_a_missing_target() {
    let folder = folder("write-missing");
    let mut host = Host::start();
    let reply = host.write(&folder.join("gone.txt"), b"x");
    assert_eq!(error(&reply), "NotFoundError");
    assert_eq!(names(&folder), [""; 0]);
    host.close();
}

#[test]
fn waits_for_a_target_that_a_sync_client_replaces() {
    let path = folder("write-sync").join("data.txt");
    let mut host = Host::start();
    let returns = thread::spawn({
        let path = path.clone();
        move || {
            thread::sleep(Duration::from_millis(200));
            fs::write(path, "synced").unwrap();
        }
    });
    assert_eq!(host.write(&path, b"mine"), json!({ "id": 1, "result": {} }));
    returns.join().unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"mine");
    host.close();
}

#[test]
fn does_not_bring_back_a_file_deleted_during_a_write() {
    let folder = folder("write-deleted");
    let path = folder.join("data.txt");
    fs::write(&path, "old").unwrap();
    let mut host = Host::start();
    host.write_chunk(1, &path, b"new ", false);
    host.read(&path);
    fs::remove_file(&path).unwrap();
    host.write_chunk(1, &path, b"content", true);
    assert_eq!(error(&host.next()), "NotFoundError");
    assert_eq!(names(&folder), [""; 0]);
    host.close();
}

#[test]
fn ignores_the_rest_of_a_failed_write() {
    let folder = folder("write-failed");
    let path = folder.join("data.txt");
    fs::write(&path, "old").unwrap();
    let mut host = Host::start();
    let chunk = |data: &str, last: bool| json!({ "id": 2, "op": "write", "path": path, "origin": "o", "data": data, "last": last });
    host.send(chunk("YWJj", false));
    host.send(chunk("not base64!", false));
    assert_eq!(error(&host.next()), "DataError");
    host.send(chunk("YWJj", true));
    // The next reply is for this request, so the last chunk got none.
    assert_eq!(host.request(json!({ "id": 3, "op": "hello" }))["id"], 3);
    host.close();
    assert_eq!(fs::read(&path).unwrap(), b"old");
    assert_eq!(names(&folder), ["data.txt"]);
}

#[test]
fn leaves_the_target_when_the_input_closes_during_a_write() {
    let folder = folder("write-closed");
    let path = folder.join("data.txt");
    fs::write(&path, "old").unwrap();
    let mut host = Host::start();
    host.write_chunk(1, &path, b"half", false);
    host.close();
    assert_eq!(fs::read(&path).unwrap(), b"old");
    assert_eq!(names(&folder), ["data.txt"]);
}

#[test]
fn refuses_to_write_a_read_only_file() {
    let path = folder("write-read-only").join("data.txt");
    fs::write(&path, "old").unwrap();
    let mut permissions = fs::metadata(&path).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&path, permissions.clone()).unwrap();
    let mut host = Host::start();
    let reply = host.write(&path, b"new");
    assert_eq!(error(&reply), "NoModificationAllowedError");
    assert_eq!(fs::read(&path).unwrap(), b"old");
    host.close();
    #[allow(clippy::permissions_set_readonly_false)]
    permissions.set_readonly(false);
    fs::set_permissions(&path, permissions).unwrap();
}

#[test]
fn survives_bad_messages() {
    let mut host = Host::start();
    let reply = host.request(json!({ "id": 1, "op": "format" }));
    assert_eq!(error(&reply), "NotSupportedError");
    host.send_bytes(b"{ not json");
    host.send_bytes(b"[]");
    let reply = host.request(json!({ "id": 2, "op": "read" }));
    assert_eq!(error(&reply), "DataError");
    assert!(host.request(json!({ "id": 3, "op": "hello" }))["result"].is_object());
    host.close();
}

#[cfg(windows)]
mod windows {
    use super::*;

    fn stream(path: &std::path::Path, name: &str) -> std::path::PathBuf {
        let mut stream = path.as_os_str().to_owned();
        stream.push(":");
        stream.push(name);
        stream.into()
    }

    #[test]
    fn marks_the_file_and_keeps_its_streams_and_access_list() {
        let folder = folder("write-streams");
        let path = folder.join("data.txt");
        fs::write(&path, "old").unwrap();
        fs::write(stream(&path, "notes"), "keep me").unwrap();
        fs::write(
            stream(&path, "Zone.Identifier"),
            "[ZoneTransfer]\r\nZoneId=0\r\n",
        )
        .unwrap();
        // An entry of its own, which a new file in the folder would not have.
        let icacls = |args: &[&str]| {
            let output = Command::new("icacls")
                .arg(&path)
                .args(args)
                .output()
                .unwrap();
            assert!(output.status.success());
            String::from_utf8_lossy(&output.stdout).into_owned()
        };
        icacls(&["/grant", "*S-1-1-0:(R)"]);
        let access = icacls(&[]);

        let mut host = Host::start();
        assert!(host.write(&path, b"new")["result"].is_object());
        assert_eq!(fs::read(&path).unwrap(), b"new");
        assert_eq!(fs::read(stream(&path, "notes")).unwrap(), b"keep me");
        assert_eq!(
            fs::read_to_string(stream(&path, "Zone.Identifier")).unwrap(),
            "[ZoneTransfer]\r\nZoneId=3\r\nHostUrl=https://app.test\r\n"
        );
        assert_eq!(icacls(&[]), access);

        // A stream can't be reached by its name.
        let (_, _, reply) = host.read(&stream(&path, "notes"));
        assert_eq!(error(&reply), "NotAllowedError");
        host.close();
    }

    #[test]
    fn waits_for_a_program_that_holds_the_file() {
        use std::os::windows::fs::OpenOptionsExt;

        let path = folder("write-locked").join("data.txt");
        fs::write(&path, "old").unwrap();
        let open = || fs::OpenOptions::new().read(true).share_mode(1).open(&path);
        let lock = open().unwrap();
        let mut host = Host::start();
        host.write_chunk(1, &path, b"new", true);
        thread::sleep(Duration::from_millis(200));
        drop(lock);
        assert!(host.next()["result"].is_object());

        let lock = open().unwrap();
        let reply = host.write(&path, b"again");
        assert_eq!(error(&reply), "NoModificationAllowedError");
        drop(lock);
        assert_eq!(fs::read(&path).unwrap(), b"new");
        host.close();
    }
}

#[cfg(unix)]
mod unix {
    use std::os::unix::fs::{PermissionsExt, symlink};

    use super::*;

    #[test]
    fn keeps_the_mode_and_follows_a_link() {
        let folder = folder("write-mode");
        let path = folder.join("data.sh");
        let link = folder.join("link");
        fs::write(&path, "old").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o750)).unwrap();
        symlink(&path, &link).unwrap();
        let mut host = Host::start();
        assert!(host.write(&link, b"new")["result"].is_object());
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(fs::read(&path).unwrap(), b"new");
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o750);
        host.close();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn quarantines_the_file_and_keeps_its_attributes() {
        let path = folder("write-attributes").join("data.txt");
        fs::write(&path, "old").unwrap();
        xattr::set(&path, "com.example.note", b"keep me").unwrap();
        let mut host = Host::start();
        assert!(host.write(&path, b"new")["result"].is_object());
        let note = xattr::get(&path, "com.example.note").unwrap().unwrap();
        assert_eq!(note, b"keep me");
        let mark = xattr::get(&path, "com.apple.quarantine").unwrap().unwrap();
        assert!(mark.starts_with(b"0081;"));
        host.close();
    }
}
