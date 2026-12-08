//! Process elevation. GPUI embeds its own `asInvoker` manifest, so elevation is
//! requested at startup by relaunching the executable with the `runas` verb.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;

use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, HANDLE};
use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::UI::Shell::{SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW, SW_SHOWNORMAL};
use windows::core::{HSTRING, PCWSTR, w};

/// Whether the current process token is elevated.
pub fn is_elevated() -> bool {
    let mut token = HANDLE::default();
    // SAFETY: plain Win32 calls with owned out-parameters; the token is closed below.
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION::default();
        let mut returned = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some(std::ptr::from_mut(&mut elevation).cast()),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut returned,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok && elevation.TokenIsElevated != 0
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum RelaunchOutcome {
    /// An elevated copy was started; the current process should exit.
    Started,
    /// The user declined the UAC prompt.
    Declined,
    Failed(String),
}

/// Starts an elevated copy of the current executable with the same arguments.
pub fn relaunch_elevated() -> RelaunchOutcome {
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(error) => return RelaunchOutcome::Failed(error.to_string()),
    };
    let file = wide(exe.as_os_str());
    let params: Vec<String> = std::env::args()
        .skip(1)
        .map(|arg| quote_argument(&arg))
        .collect();
    let params = wide(OsStr::new(&params.join(" ")));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: every pointer in `info` borrows a buffer that outlives the call.
    match unsafe { ShellExecuteExW(&mut info) } {
        Ok(()) => RelaunchOutcome::Started,
        Err(error) if error.code() == ERROR_CANCELLED.to_hresult() => RelaunchOutcome::Declined,
        Err(error) => RelaunchOutcome::Failed(error.message()),
    }
}

/// Shows a blocking error dialog; used before any window exists.
pub fn show_error(title: &str, text: &str) {
    let title = HSTRING::from(title);
    let text = HSTRING::from(text);
    // SAFETY: both strings outlive the call; no owner window.
    unsafe { MessageBoxW(None, &text, &title, MB_OK | MB_ICONERROR) };
}

fn wide(value: &OsStr) -> Vec<u16> {
    value.encode_wide().chain(std::iter::once(0)).collect()
}

fn quote_argument(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        return arg.to_owned();
    }
    format!("\"{}\"", arg.replace('"', "\\\""))
}
