use std::os::unix::process::parent_id;

use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSAlert, NSAlertSecondButtonReturn, NSAlertStyle, NSApplication,
    NSApplicationActivationOptions, NSApplicationActivationPolicy, NSRunningApplication,
};
use objc2_foundation::NSString;
use rfd::FileDialog;

use crate::error::Result;
use crate::names::Filter;

/// Creates the application that panels need, without a Dock icon, and puts it in front while the
/// dialog is open. Without the way back, Firefox stays inactive and ignores the next click.
pub fn in_front<T>(show: impl FnOnce() -> T) -> T {
    let Some(main_thread) = MainThreadMarker::new() else {
        return show();
    };
    let application = NSApplication::sharedApplication(main_thread);
    application.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    #[allow(deprecated)]
    application.activateIgnoringOtherApps(true);
    let answer = show();
    let firefox =
        NSRunningApplication::runningApplicationWithProcessIdentifier(parent_id().cast_signed());
    if let Some(firefox) = firefox.filter(|_| application.isActive()) {
        firefox.activateWithOptions(NSApplicationActivationOptions::empty());
    }
    answer
}

pub fn own(dialog: FileDialog) -> FileDialog {
    dialog
}

/// A panel treats "*" as an extension. The open panel also merges all entries into one list, so
/// it gets none when it accepts every file.
pub fn native_filters(filters: &[Filter], save: bool) -> &[Filter] {
    match filters.last() {
        Some(last) if last.extensions == ["*"] && save => &filters[..filters.len() - 1],
        Some(last) if last.extensions == ["*"] => &[],
        _ => filters,
    }
}

pub fn confirm(title: &str, message: &str) -> Result<bool> {
    // The first button is the default.
    let answer = alert(
        NSAlertStyle::Informational,
        title,
        message,
        &["Don't allow", "Allow"],
    );
    Ok(answer == Some(NSAlertSecondButtonReturn))
}

pub fn tell(warning: bool, title: &str, message: &str) {
    let style = match warning {
        true => NSAlertStyle::Warning,
        false => NSAlertStyle::Informational,
    };
    alert(style, title, message, &["OK"]);
}

/// The alerts of rfd belong to a system process and stay on the screen when this program ends.
fn alert(style: NSAlertStyle, title: &str, message: &str, buttons: &[&str]) -> Option<isize> {
    let alert = NSAlert::new(MainThreadMarker::new()?);
    alert.setAlertStyle(style);
    alert.setMessageText(&NSString::from_str(title));
    alert.setInformativeText(&NSString::from_str(message));
    for button in buttons {
        alert.addButtonWithTitle(&NSString::from_str(button));
    }
    Some(alert.runModal())
}
