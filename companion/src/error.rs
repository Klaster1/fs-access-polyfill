use std::io::{self, ErrorKind};

use serde::Serialize;

use crate::sys;

/// A `DOMException` for the page. The message is a constant, so it can't hold a path.
#[derive(Debug, PartialEq, Serialize)]
pub struct Error {
    pub name: &'static str,
    pub message: &'static str,
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Copy)]
pub enum Action {
    Read,
    Write,
}

pub const NOT_FOUND: Error = Error::new("NotFoundError", "The file or folder doesn't exist.");
pub const READ_ONLY: Error = Error::new("NoModificationAllowedError", "The file is read-only.");
pub const BAD_REQUEST: Error = Error::new("DataError", "The request is not valid.");

impl Error {
    pub const fn new(name: &'static str, message: &'static str) -> Self {
        Self { name, message }
    }

    pub fn from_io(error: &io::Error, action: Action) -> Self {
        if sys::is_locked(error) {
            return Self::new(
                "NoModificationAllowedError",
                "Another program is using the file.",
            );
        }
        match error.kind() {
            ErrorKind::NotFound | ErrorKind::NotADirectory => NOT_FOUND,
            ErrorKind::PermissionDenied => {
                Self::new("NotAllowedError", "The system denies access to the file.")
            }
            ErrorKind::ReadOnlyFilesystem => READ_ONLY,
            ErrorKind::StorageFull | ErrorKind::QuotaExceeded => {
                Self::new("QuotaExceededError", "The disk is full.")
            }
            _ => match action {
                Action::Read => Self::new("NotReadableError", "The file can't be read."),
                Action::Write => Self::new("InvalidStateError", "The file can't be saved."),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_io_errors_to_dom_exceptions() {
        let name = |kind: ErrorKind, action| Error::from_io(&kind.into(), action).name;
        assert_eq!(name(ErrorKind::NotFound, Action::Read), "NotFoundError");
        assert_eq!(
            name(ErrorKind::PermissionDenied, Action::Write),
            "NotAllowedError"
        );
        assert_eq!(
            name(ErrorKind::ReadOnlyFilesystem, Action::Write),
            "NoModificationAllowedError"
        );
        assert_eq!(
            name(ErrorKind::StorageFull, Action::Write),
            "QuotaExceededError"
        );
        assert_eq!(name(ErrorKind::Other, Action::Read), "NotReadableError");
        assert_eq!(name(ErrorKind::Other, Action::Write), "InvalidStateError");
    }

    #[cfg(windows)]
    #[test]
    fn knows_the_windows_codes() {
        let name = |code| Error::from_io(&io::Error::from_raw_os_error(code), Action::Write).name;
        for code in [2, 3, 15, 53, 67] {
            assert_eq!(name(code), "NotFoundError", "{code}");
        }
        assert_eq!(name(5), "NotAllowedError");
        for code in [19, 32, 33] {
            assert_eq!(name(code), "NoModificationAllowedError", "{code}");
        }
        for code in [39, 112, 1295] {
            assert_eq!(name(code), "QuotaExceededError", "{code}");
        }
    }
}
