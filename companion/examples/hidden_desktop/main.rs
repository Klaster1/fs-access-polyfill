//! Runs a program on a desktop of its own and answers its dialogs, so nothing appears on the
//! user's screen. Child processes stay on that desktop.
//!
//! `hidden_desktop <exe> [args…]` exits with the code of the program. Closing its input kills the
//! program and everything that it started. The output of the program, and its errors, go to
//! stderr. Each line of input is one command:
//!
//! - `{"answer":"file","path":"C:\\a.txt"}` types into the next file dialog and accepts it,
//!   also the question about overwriting. Quoted paths select several files.
//! - `{"answer":"cancel"}` closes the next dialog.
//! - `{"answer":"button","text":"Allow"}` presses that button of the next message.
//! - `{"stdin":"…base64…"}` writes to the input of the program, and `{"stdin":null}` closes it.
//!
//! An answer can have `"screenshot":"file.png"`, or `.bmp`. Each answer prints one line with the
//! title and texts of the dialog, its default button or the prefilled name of a file dialog, or
//! an error.

#[cfg(windows)]
mod windows_desktop;

fn main() -> std::process::ExitCode {
    #[cfg(windows)]
    return windows_desktop::run();
    #[cfg(not(windows))]
    {
        eprintln!("This helper is for Windows only.");
        std::process::ExitCode::FAILURE
    }
}
