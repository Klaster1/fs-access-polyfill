use std::num::NonZeroIsize;

use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawWindowHandle,
    Win32WindowHandle, WindowHandle,
};
use rfd::{FileDialog, MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetForegroundWindow};

use crate::names::Filter;

/// The Firefox window in front, which the dialogs belong to.
struct Owner(NonZeroIsize);

impl HasWindowHandle for Owner {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let handle = RawWindowHandle::Win32(Win32WindowHandle::new(self.0));
        // The handle is only a number to Windows, which checks it on each use.
        Ok(unsafe { WindowHandle::borrow_raw(handle) })
    }
}

impl HasDisplayHandle for Owner {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(DisplayHandle::windows())
    }
}

fn firefox_window() -> Option<Owner> {
    unsafe {
        let window = GetForegroundWindow();
        let mut class = [0u16; 64];
        let length = GetClassNameW(window, &mut class).max(0) as usize;
        let firefox = String::from_utf16_lossy(&class[..length]) == "MozillaWindowClass";
        NonZeroIsize::new(window.0 as isize)
            .filter(|_| firefox)
            .map(Owner)
    }
}

pub fn in_front<T>(show: impl FnOnce() -> T) -> T {
    show()
}

pub fn own(dialog: FileDialog) -> FileDialog {
    match firefox_window() {
        Some(owner) => dialog.set_parent(&owner),
        None => dialog,
    }
}

fn message_dialog(title: &str, message: &str) -> MessageDialog {
    let dialog = MessageDialog::new()
        .set_title(title)
        .set_description(message);
    match firefox_window() {
        Some(owner) => dialog.set_parent(&owner),
        None => dialog,
    }
}

pub fn native_filters(filters: &[Filter], _save: bool) -> &[Filter] {
    match filters {
        // Windows adds this entry itself, and it would become the default extension.
        [only] if only.extensions == ["*"] => &[],
        _ => filters,
    }
}

pub fn confirm(title: &str, message: &str) -> crate::error::Result<bool> {
    // The first button is the default.
    let buttons = MessageButtons::OkCancelCustom("Don't allow".into(), "Allow".into());
    let answer = message_dialog(title, message).set_buttons(buttons).show();
    Ok(answer == MessageDialogResult::Custom("Allow".into()))
}

pub fn tell(warning: bool, title: &str, message: &str) {
    let level = match warning {
        true => MessageLevel::Warning,
        false => MessageLevel::Info,
    };
    message_dialog(title, message).set_level(level).show();
}
