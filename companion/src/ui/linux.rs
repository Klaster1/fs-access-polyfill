use rfd::FileDialog;

use super::prompts;
use crate::error::Result;
use crate::names::Filter;

pub fn in_front<T>(show: impl FnOnce() -> T) -> T {
    show()
}

pub fn own(dialog: FileDialog) -> FileDialog {
    dialog
}

pub fn native_filters(filters: &[Filter], _save: bool) -> &[Filter] {
    filters
}

/// Closing the window means no.
pub fn confirm(title: &str, message: &str) -> Result<bool> {
    prompts::ask(&prompts::question(title, message)).ok_or(prompts::NO_PROGRAM)
}

/// Without a dialog program the message only goes to stderr.
pub fn tell(warning: bool, title: &str, message: &str) {
    let _ = prompts::ask(&prompts::message(warning, title, message));
}
