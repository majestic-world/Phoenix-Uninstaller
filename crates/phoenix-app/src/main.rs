#![windows_subsystem = "windows"]

use std::borrow::Cow;

mod shell;
mod theme;

use gpui_kit::component::TitleBar;
use gpui_kit::*;
use phoenix_core::elevation::{self, RelaunchOutcome};

// Icons the default component set does not include.
assets::icon_assets!(
    ExtraIcons,
    [
        Trash,
        FolderCheck,
        DatabaseCheck,
        PackageCheck,
        TriangleAlert
    ]
);

/// The component library's default icons plus `ExtraIcons`.
struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match ExtraIcons.load(path)? {
            Some(icon) => Ok(Some(icon)),
            None => assets::Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut names = ExtraIcons.list(path)?;
        names.extend(assets::Assets.list(path)?);
        Ok(names)
    }
}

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
            elevation::show_error(
                "Phoenix Uninstaller",
                &format!(
                    "Não foi possível pedir permissão de administrador. O Phoenix Uninstaller \
                     precisa dela para desinstalar programas e remover restos.\n\nDetalhe: {reason}"
                ),
            );
            false
        }
    }
}

fn main() {
    if !ensure_elevated() {
        return;
    }
    application().with_assets(AppAssets).run(|cx| {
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
