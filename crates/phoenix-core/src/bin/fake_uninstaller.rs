//! Stand-in uninstaller for integration tests.
//!
//! `--child-delay-ms N` relaunches itself as a child that does the work after
//! `N` ms, while the parent exits at once (like NSIS and Inno uninstallers that
//! copy themselves to %TEMP%). The work is: write `--marker FILE`, then delete
//! `--delete-key PATH` under HKEY_CURRENT_USER. `--exit CODE` sets the exit code.

use std::path::Path;
use std::process::Command;
use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Controls::{
    ICC_PROGRESS_CLASS, INITCOMMONCONTROLSEX, InitCommonControlsEx, PBM_SETMARQUEE, PBM_SETPOS,
    PBM_SETRANGE32, PBS_MARQUEE, PROGRESS_CLASSW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, GWL_STYLE, MSG, PM_REMOVE, PeekMessageW,
    SW_SHOWNOACTIVATE, SendMessageW, SetWindowLongW, ShowWindow, TranslateMessage, WS_CHILD,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP, WS_VISIBLE,
};
use windows::core::w;

fn value(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|arg| arg == name)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

#[expect(
    clippy::zombie_processes,
    reason = "the parent exits before its child, like uninstallers that relaunch from %TEMP%"
)]
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(delay) = value(&args, "--child-delay-ms") {
        let mut child = Command::new(std::env::current_exe().expect("own path"));
        child.args(["--sleep-ms", &delay]);
        for name in ["--marker", "--delete-key", "--progress-control"] {
            if let Some(value) = value(&args, name) {
                child.args([name, &value]);
            }
        }
        child.spawn().expect("spawn child");
    } else {
        if let Some(delay) = value(&args, "--sleep-ms").and_then(|ms| ms.parse().ok()) {
            std::thread::sleep(Duration::from_millis(delay));
        }
        if let Some(path) = value(&args, "--progress-control") {
            progress_window(Path::new(&path));
        }
        if let Some(marker) = value(&args, "--marker") {
            std::fs::write(marker, b"done").expect("write marker");
        }
        if let Some(key) = value(&args, "--delete-key") {
            windows_registry::CURRENT_USER
                .remove_tree(&key)
                .expect("delete key");
        }
    }
    std::process::exit(
        value(&args, "--exit")
            .and_then(|code| code.parse().ok())
            .unwrap_or(0),
    );
}

/// A non-activating, read-only test target. Removing the control file closes it.
fn progress_window(path: &Path) {
    let controls = INITCOMMONCONTROLSEX {
        dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
        dwICC: ICC_PROGRESS_CLASS,
    };
    let mut mode = String::new();
    let mut windows: Option<(HWND, HWND)> = None;
    // SAFETY: this thread owns the fixture windows and pumps their messages.
    unsafe {
        assert!(InitCommonControlsEx(&controls).as_bool());
        while let Ok(command) = std::fs::read_to_string(path) {
            if command == "unresponsive" {
                // Keep the HWND and its value, but stop servicing the UIA proxy.
                std::thread::sleep(Duration::from_millis(10));
                continue;
            }
            if !command.is_empty() && mode != command {
                if command == "none" {
                    if let Some((parent, _)) = windows.take() {
                        DestroyWindow(parent).unwrap();
                    }
                } else {
                    let (parent, bar) = *windows.get_or_insert_with(|| {
                        let parent = CreateWindowExW(
                            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                            w!("STATIC"),
                            w!("Phoenix test"),
                            WS_POPUP,
                            4,
                            4,
                            160,
                            20,
                            None,
                            None,
                            None,
                            None,
                        )
                        .unwrap();
                        let bar = CreateWindowExW(
                            Default::default(),
                            PROGRESS_CLASSW,
                            None,
                            WS_CHILD | WS_VISIBLE,
                            0,
                            0,
                            160,
                            20,
                            Some(parent),
                            None,
                            None,
                            None,
                        )
                        .unwrap();
                        (parent, bar)
                    });
                    let marquee = command == "marquee";
                    let style = (WS_CHILD | WS_VISIBLE).0 | if marquee { PBS_MARQUEE } else { 0 };
                    SetWindowLongW(bar, GWL_STYLE, style as i32);
                    // A non-zero minimum exercises range normalization in the client.
                    SendMessageW(bar, PBM_SETRANGE32, Some(WPARAM(20)), Some(LPARAM(220)));
                    SendMessageW(
                        bar,
                        PBM_SETPOS,
                        Some(WPARAM(command.parse().unwrap_or(80))),
                        None,
                    );
                    SendMessageW(bar, PBM_SETMARQUEE, Some(WPARAM(marquee as usize)), None);
                    let _ = ShowWindow(parent, SW_SHOWNOACTIVATE);
                }
                mode = command;
            }
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        if let Some((parent, _)) = windows {
            DestroyWindow(parent).unwrap();
        }
    }
}
