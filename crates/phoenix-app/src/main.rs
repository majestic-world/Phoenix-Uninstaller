#![windows_subsystem = "windows"]

mod shell;
mod theme;

use gpui_kit::component::TitleBar;
use gpui_kit::*;
use phoenix_core::elevation::{self, RelaunchOutcome};

/// Release builds always run elevated: uninstallers and leftovers under HKLM and
/// Program Files need it. Debug builds run as the invoking user so `cargo run`
/// works from a normal terminal while developing.
fn ensure_elevated() -> bool {
    if cfg!(debug_assertions) || elevation::is_elevated() {
        return true;
    }
    match elevation::relaunch_elevated() {
        RelaunchOutcome::Started | RelaunchOutcome::Declined => false,
        RelaunchOutcome::Failed(reason) => {
            eprintln!("failed to request elevation: {reason}");
            false
        }
    }
}

fn main() {
    if !ensure_elevated() {
        return;
    }
    application().with_assets(assets::Assets).run(|cx| {
        init(cx);
        theme::apply(cx);
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some("Phoenix Uninstaller".into()),
                ..TitleBar::title_bar_options()
            }),
            window_bounds: Some(WindowBounds::centered(None, size(px(1280.), px(820.)), cx)),
            window_min_size: Some(size(px(960.), px(600.))),
            ..TitleBar::window_options()
        };
        open_window(options, cx, |window, cx| {
            cx.new(|cx| shell::Shell::new(window, cx))
        })
        .detach_and_log_err(cx);
    });
}
