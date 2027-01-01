//! The helper starts itself on the new desktop, and that second process does all the work. So
//! every window it can see or create is on that desktop.

use std::env;
use std::io::{BufRead, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::process::{Child, ChildStdin, Command, ExitCode, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, HPALETTE, ReleaseDC,
    SelectObject,
};
use windows::Win32::Graphics::GdiPlus::{
    GdipCreateBitmapFromHBITMAP, GdipDisposeImage, GdipSaveImageToFile, GdiplusShutdown,
    GdiplusStartup, GdiplusStartupInput, GpBitmap,
};
use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject,
};
use windows::Win32::System::StationsAndDesktops::{
    CreateDesktopW, DESKTOP_CONTROL_FLAGS, GetThreadDesktop, GetUserObjectInformationW, UOI_NAME,
};
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, CreateProcessW, GetCurrentThreadId, GetExitCodeProcess,
    INFINITE, PROCESS_INFORMATION, ResumeThread, STARTF_USESTDHANDLES, STARTUPINFOW,
    WaitForSingleObject,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationInvokePattern,
    TreeScope_Descendants, UIA_ButtonControlTypeId, UIA_InvokePatternId, UIA_TextControlTypeId,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, GWL_STYLE, GetClassNameW, GetDlgItem, GetParent, GetWindowLongW,
    GetWindowTextW, IsWindow, IsWindowVisible, PostMessageW, SMTO_ABORTIFHUNG, SendMessageTimeoutW,
    WM_CLOSE, WM_GETTEXT,
};
use windows::core::{BOOL, GUID, Interface, PCWSTR, PWSTR};

/// Set for the second process.
const INSIDE: &str = "HIDDEN_DESKTOP_NAME";
const TIMEOUT: Duration = Duration::from_secs(15);
const DESKTOP_ALL_ACCESS: u32 = 0x01ff;
const BM_CLICK: u32 = 0x00f5;
const EM_REPLACESEL: u32 = 0x00c2;
const EM_SETSEL: u32 = 0x00b1;
const CB_GETCOUNT: u32 = 0x0146;
const CB_GETLBTEXT: u32 = 0x0148;
const TDM_CLICK_BUTTON: u32 = 0x0400 + 102;
const IDOK: i32 = 1;
const IDYES: usize = 6;
/// The file name box of the open dialog. The save dialog has it elsewhere.
const OPEN_NAME_BOX: i32 = 1148;

pub fn run() -> ExitCode {
    let result = match env::var(INSIDE) {
        Ok(desktop) => inside(&desktop),
        Err(_) => outside(),
    };
    match result {
        Ok(code) => ExitCode::from(code as u8),
        Err(error) => {
            eprintln!("hidden_desktop: {error}");
            ExitCode::FAILURE
        }
    }
}

type Failure = Box<dyn std::error::Error>;

fn wide(text: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

/// Creates the desktop and starts this helper again on it, inside a job that ends with this
/// process.
fn outside() -> Result<u32, Failure> {
    let name = format!("hidden-desktop-{}", std::process::id());
    let mut desktop = wide(&name);
    let exe = env::current_exe()?;
    // Arguments of test programs and of Firefox have no quotes inside.
    let mut command = format!("\"{}\"", exe.display());
    for argument in env::args().skip(1) {
        command.push_str(&format!(" \"{argument}\""));
    }
    let mut command = wide(command);
    unsafe {
        CreateDesktopW(
            PCWSTR(desktop.as_ptr()),
            None,
            None,
            DESKTOP_CONTROL_FLAGS(0),
            DESKTOP_ALL_ACCESS,
            None,
        )?;
        let job = CreateJobObjectW(None, PCWSTR::null())?;
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            std::ptr::from_ref(&limits).cast(),
            size_of_val(&limits) as u32,
        )?;

        // SAFETY: the block is only read after this line, and no other thread runs.
        env::set_var(INSIDE, &name);
        let standard = |n: u32| {
            windows::Win32::System::Console::GetStdHandle(
                windows::Win32::System::Console::STD_HANDLE(n),
            )
        };
        let startup = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            lpDesktop: PWSTR(desktop.as_mut_ptr()),
            dwFlags: STARTF_USESTDHANDLES,
            hStdInput: standard(-10i32 as u32)?,
            hStdOutput: standard(-11i32 as u32)?,
            hStdError: standard(-12i32 as u32)?,
            ..Default::default()
        };
        let mut process = PROCESS_INFORMATION::default();
        CreateProcessW(
            None,
            Some(PWSTR(command.as_mut_ptr())),
            None,
            None,
            true,
            CREATE_NO_WINDOW | CREATE_SUSPENDED,
            None,
            None,
            &startup,
            &mut process,
        )?;
        AssignProcessToJobObject(job, process.hProcess)?;
        ResumeThread(process.hThread);
        WaitForSingleObject(process.hProcess, INFINITE);
        let mut code = 1;
        GetExitCodeProcess(process.hProcess, &mut code)?;
        Ok(code)
    }
}

fn current_desktop() -> Result<String, Failure> {
    let mut name = [0u16; 128];
    unsafe {
        let desktop = GetThreadDesktop(GetCurrentThreadId())?;
        GetUserObjectInformationW(
            windows::Win32::Foundation::HANDLE(desktop.0),
            UOI_NAME,
            Some(name.as_mut_ptr().cast()),
            size_of_val(&name) as u32,
            None,
        )?;
    }
    let length = name.iter().position(|&c| c == 0).unwrap_or(name.len());
    Ok(String::from_utf16_lossy(&name[..length]))
}

fn inside(desktop: &str) -> Result<u32, Failure> {
    // Nothing may start on the user's desktop.
    if current_desktop()? != desktop {
        return Err("this process is not on the hidden desktop".into());
    }
    // SAFETY: no other thread runs yet.
    unsafe { env::remove_var(INSIDE) };
    let mut args = env::args_os().skip(1);
    let exe = args.next().ok_or("no program given")?;
    let mut child = Command::new(exe)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::from(std::io::stderr()))
        .creation_flags(CREATE_NO_WINDOW.0)
        .spawn()?;
    let input = child.stdin.take();
    // When this process ends, the outer one closes the job, which kills the children.
    let commands = thread::spawn(move || commands(input));
    wait(&mut child, commands)
}

fn wait(child: &mut Child, commands: thread::JoinHandle<()>) -> Result<u32, Failure> {
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status.code().unwrap_or(1) as u32);
        }
        if commands.is_finished() {
            return Ok(1);
        }
        thread::sleep(Duration::from_millis(20));
    }
}

fn commands(mut input: Option<ChildStdin>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { return };
        let Ok(command) = serde_json::from_str::<Value>(&line) else {
            println!("{}", json!({ "error": "bad command" }));
            continue;
        };
        if let Some(data) = command.get("stdin") {
            match data.as_str().and_then(|data| STANDARD.decode(data).ok()) {
                Some(data) => {
                    if let Some(input) = &mut input {
                        let _ = input.write_all(&data).and_then(|()| input.flush());
                    }
                }
                None => input = None,
            }
            continue;
        }
        let reply = answer(&command).unwrap_or_else(|error| json!({ "error": error.to_string() }));
        println!("{reply}");
    }
}

// Windows

fn class(window: HWND) -> String {
    let mut name = [0u16; 128];
    let length = unsafe { GetClassNameW(window, &mut name) }.max(0) as usize;
    String::from_utf16_lossy(&name[..length])
}

unsafe extern "system" fn collect(window: HWND, list: LPARAM) -> BOOL {
    // SAFETY: `list` is the vector of the caller, which waits for the enumeration.
    unsafe { (*(list.0 as *mut Vec<HWND>)).push(window) };
    true.into()
}

fn top_windows() -> Vec<HWND> {
    let mut list = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&raw mut list as isize));
    }
    list
}

fn descendants(window: HWND) -> Vec<HWND> {
    let mut list: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumChildWindows(Some(window), Some(collect), LPARAM(&raw mut list as isize));
    }
    list
}

fn dialogs() -> Vec<HWND> {
    top_windows()
        .into_iter()
        .filter(|&window| unsafe {
            class(window) == "#32770"
                && IsWindowVisible(window).as_bool()
                && windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(window).as_bool()
        })
        .collect()
}

fn is_file_dialog(window: HWND) -> bool {
    descendants(window)
        .iter()
        .any(|&child| class(child) == "DUIViewWndClassName")
}

fn name_box(dialog: HWND) -> Option<HWND> {
    let scope = unsafe { GetDlgItem(Some(dialog), OPEN_NAME_BOX) }.unwrap_or_else(|_| {
        descendants(dialog)
            .into_iter()
            .find(|&child| class(child) == "DUIViewWndClassName")
            .unwrap_or_default()
    });
    descendants(scope).into_iter().find(|&child| unsafe {
        class(child) == "Edit" && GetParent(child).is_ok_and(|parent| class(parent) == "ComboBox")
    })
}

fn send(window: HWND, message: u32, wparam: usize, lparam: isize) -> usize {
    let mut result = 0;
    unsafe {
        SendMessageTimeoutW(
            window,
            message,
            WPARAM(wparam),
            LPARAM(lparam),
            SMTO_ABORTIFHUNG,
            5000,
            Some(&mut result),
        );
    }
    result
}

fn post(window: HWND, message: u32, wparam: usize) {
    unsafe {
        let _ = PostMessageW(Some(window), message, WPARAM(wparam), LPARAM(0));
    }
}

fn control_text(window: HWND) -> String {
    let mut text = [0u16; 2048];
    let length = send(window, WM_GETTEXT, text.len(), text.as_mut_ptr() as isize);
    String::from_utf16_lossy(&text[..length.min(text.len())])
}

fn combo_items(combo: HWND) -> Vec<String> {
    let count = send(combo, CB_GETCOUNT, 0, 0).min(100);
    (0..count)
        .map(|index| {
            let mut text = [0u16; 512];
            let length = send(combo, CB_GETLBTEXT, index, text.as_mut_ptr() as isize);
            String::from_utf16_lossy(&text[..length.min(text.len())])
        })
        .collect()
}

fn default_button(dialog: HWND) -> Option<String> {
    descendants(dialog).into_iter().find_map(|child| {
        let style = unsafe { GetWindowLongW(child, GWL_STYLE) };
        // The low bits hold the button type, and 1 is BS_DEFPUSHBUTTON.
        (class(child) == "Button" && style & 0xf == 1).then(|| control_text(child))
    })
}

// Answers

fn until<T>(mut find: impl FnMut() -> Option<T>) -> Option<T> {
    let start = Instant::now();
    loop {
        if let Some(found) = find() {
            return Some(found);
        }
        if start.elapsed() > TIMEOUT {
            return None;
        }
        thread::sleep(Duration::from_millis(50));
    }
}

fn elements(dialog: HWND) -> Result<(IUIAutomation, Vec<IUIAutomationElement>), Failure> {
    unsafe {
        let automation: IUIAutomation =
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        let root = automation.ElementFromHandle(dialog)?;
        let all = root.FindAll(TreeScope_Descendants, &automation.CreateTrueCondition()?)?;
        let list = (0..all.Length()?)
            .map(|index| all.GetElement(index))
            .collect::<windows::core::Result<_>>()?;
        Ok((automation, list))
    }
}

fn answer(command: &Value) -> Result<Value, Failure> {
    let kind = command["answer"].as_str().ok_or("unknown command")?;
    let dialog = until(|| {
        let dialog = *dialogs().first()?;
        // A file dialog fills itself after it appears.
        (!is_file_dialog(dialog) || name_box(dialog).is_some()).then_some(dialog)
    })
    .ok_or("no dialog within 15 s")?;
    thread::sleep(Duration::from_millis(300));

    let mut title = [0u16; 256];
    let length = unsafe { GetWindowTextW(dialog, &mut title) }.max(0) as usize;
    let mut reply = json!({ "title": String::from_utf16_lossy(&title[..length]) });
    let file_dialog = is_file_dialog(dialog);
    let name = file_dialog.then(|| name_box(dialog)).flatten();
    if let Some(name) = name {
        let name_combo = unsafe { GetParent(name) }.ok();
        let texts: Vec<String> = descendants(dialog)
            .into_iter()
            .filter(|&child| class(child) == "ComboBox" && Some(child) != name_combo)
            .flat_map(combo_items)
            .collect();
        reply["texts"] = json!(texts);
        reply["name"] = control_text(name).into();
    } else {
        let mut texts = Vec::new();
        for element in elements(dialog)?.1 {
            let kind = unsafe { element.CurrentControlType()? };
            if kind == UIA_TextControlTypeId || kind == UIA_ButtonControlTypeId {
                let name = unsafe { element.CurrentName()? };
                texts.push(String::from_utf16_lossy(&name));
            }
        }
        reply["texts"] = json!(texts);
        reply["default"] = json!(default_button(dialog));
    }
    if let Some(file) = command["screenshot"].as_str() {
        screenshot(dialog, file)?;
    }

    match kind {
        "cancel" => post(dialog, WM_CLOSE, 0),
        "file" => {
            let name = name.ok_or("this is not a file dialog")?;
            let path = wide(command["path"].as_str().ok_or("no path")?);
            // WM_SETTEXT doesn't count as typing. A dialog that hides known extensions then ignores it.
            send(name, EM_SETSEL, 0, -1);
            send(name, EM_REPLACESEL, 0, path.as_ptr() as isize);
            let ok = unsafe { GetDlgItem(Some(dialog), IDOK)? };
            post(ok, BM_CLICK, 0);
            accept_overwrite(dialog)?;
        }
        "button" => {
            let text = command["text"].as_str().ok_or("no text")?;
            press(dialog, text)?;
        }
        _ => return Err("unknown answer".into()),
    }
    until(|| unsafe {
        (!IsWindow(Some(dialog)).as_bool() || !IsWindowVisible(dialog).as_bool()).then_some(())
    })
    .ok_or("the dialog did not close")?;
    Ok(reply)
}

fn accept_overwrite(dialog: HWND) -> Result<(), Failure> {
    until(|| {
        if !unsafe { IsWindow(Some(dialog)).as_bool() && IsWindowVisible(dialog).as_bool() } {
            return Some(());
        }
        // The file dialog is disabled while it asks.
        if let Some(&question) = dialogs().iter().find(|&&other| other != dialog) {
            thread::sleep(Duration::from_millis(300));
            post(question, TDM_CLICK_BUTTON, IDYES);
        }
        None
    })
    .ok_or_else(|| "the file dialog did not accept the path".into())
}

fn press(dialog: HWND, text: &str) -> Result<(), Failure> {
    for element in elements(dialog)?.1 {
        unsafe {
            if element.CurrentControlType()? == UIA_ButtonControlTypeId
                && String::from_utf16_lossy(&element.CurrentName()?) == text
            {
                let pattern: IUIAutomationInvokePattern =
                    element.GetCurrentPattern(UIA_InvokePatternId)?.cast()?;
                pattern.Invoke()?;
                return Ok(());
            }
        }
    }
    Err(format!("no button \"{text}\"").into())
}

fn screenshot(window: HWND, file: &str) -> Result<(), Failure> {
    let encoder = if file.to_ascii_lowercase().ends_with(".bmp") {
        GUID::from_u128(0x557cf400_1a04_11d3_9a73_0000f81ef32e)
    } else {
        GUID::from_u128(0x557cf406_1a04_11d3_9a73_0000f81ef32e)
    };
    unsafe {
        let mut area = RECT::default();
        windows::Win32::UI::WindowsAndMessaging::GetWindowRect(window, &mut area)?;
        let screen = GetDC(None);
        let memory = CreateCompatibleDC(Some(screen));
        let bitmap = CreateCompatibleBitmap(screen, area.right - area.left, area.bottom - area.top);
        let previous = SelectObject(memory, bitmap.into());
        // 2 is PW_RENDERFULLCONTENT.
        let printed = PrintWindow(window, memory, PRINT_WINDOW_FLAGS(2));
        SelectObject(memory, previous);

        let mut token = 0;
        let startup = GdiplusStartupInput {
            GdiplusVersion: 1,
            ..Default::default()
        };
        GdiplusStartup(&mut token, &startup, std::ptr::null_mut());
        let mut image: *mut GpBitmap = std::ptr::null_mut();
        GdipCreateBitmapFromHBITMAP(bitmap, HPALETTE::default(), &mut image);
        let path = wide(file);
        let saved = GdipSaveImageToFile(
            image.cast(),
            PCWSTR(path.as_ptr()),
            &encoder,
            std::ptr::null(),
        );
        GdipDisposeImage(image.cast());
        GdiplusShutdown(token);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);
        if !printed.as_bool() || saved.0 != 0 {
            return Err("the screenshot failed".into());
        }
    }
    Ok(())
}
