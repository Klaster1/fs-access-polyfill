//! The native dialogs. Every function here must run on the main thread.

use std::path::PathBuf;

use rfd::FileDialog;

use crate::NAME;
use crate::dialogs::{PickDialog, Question};
use crate::error::Result;

#[cfg_attr(windows, path = "ui/windows.rs")]
#[cfg_attr(target_os = "macos", path = "ui/macos.rs")]
#[cfg_attr(target_os = "linux", path = "ui/linux.rs")]
mod native;

// The tests of the command lines run on every system.
#[cfg(any(target_os = "linux", test))]
mod prompts;

/// Returns `None` when the user closes the dialog.
pub fn pick(options: &PickDialog) -> Option<Vec<PathBuf>> {
    let mut dialog = native::own(FileDialog::new());
    for filter in native::native_filters(&options.filters, options.save) {
        dialog = dialog.add_filter(&filter.name, &filter.extensions);
    }
    if let Some(directory) = &options.directory {
        dialog = dialog.set_directory(directory);
    }
    if let Some(name) = &options.file_name {
        dialog = dialog.set_file_name(name);
    }
    native::in_front(|| {
        if options.save {
            dialog.save_file().map(|path| vec![path])
        } else if options.multiple {
            dialog.pick_files()
        } else {
            dialog.pick_file().map(|path| vec![path])
        }
    })
}

/// "Don't allow" is the default, and closing the dialog means no.
pub fn confirm(question: &Question) -> Result<bool> {
    native::in_front(|| native::confirm(question.title, &question.message))
}

/// A message with one button.
pub fn tell(warning: bool, message: &str) {
    native::in_front(|| native::tell(warning, NAME, message));
}
