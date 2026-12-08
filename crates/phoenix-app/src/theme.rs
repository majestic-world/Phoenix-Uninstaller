//! Dark theme with a green accent, inspired by the IObit layout but with its own palette.

use gpui_kit::component::theme::{Theme, ThemeMode};
use gpui_kit::{App, Hsla, rgb};

pub const ACCENT: u32 = 0x34d36d;
pub const ACCENT_HOVER: u32 = 0x4fe083;
pub const ACCENT_ACTIVE: u32 = 0x27b85a;
pub const BACKGROUND: u32 = 0x151719;
pub const SURFACE: u32 = 0x1d2023;
pub const ROW: u32 = 0x23272b;
pub const ROW_HOVER: u32 = 0x2a2f34;
pub const BORDER: u32 = 0x2e3338;
/// Dialogs sit over the dimmed programs screen.
pub const DIALOG: u32 = 0x181a1d;
/// The idle part of the progress ring.
pub const RING_TRACK: u32 = 0x2c3136;
pub const NEUTRAL_BUTTON: u32 = 0x353b41;
pub const NEUTRAL_BUTTON_HOVER: u32 = 0x40474e;
pub const FOREGROUND: u32 = 0xe6e8ea;
pub const MUTED: u32 = 0x9aa1a8;
pub const DANGER: u32 = 0xe5534b;
pub const WARNING: u32 = 0xe0a83a;

pub fn color(hex: u32) -> Hsla {
    rgb(hex).into()
}

pub fn apply(cx: &mut App) {
    Theme::change(ThemeMode::Dark, None, cx);
    Theme::update(cx, |theme| {
        let c = &mut theme.colors;
        c.background = color(BACKGROUND);
        c.foreground = color(FOREGROUND);
        c.border = color(BORDER);
        c.muted = color(SURFACE);
        c.muted_foreground = color(MUTED);
        c.primary = color(ACCENT);
        c.primary_hover = color(ACCENT_HOVER);
        c.primary_active = color(ACCENT_ACTIVE);
        c.primary_foreground = color(0x0d1a12);
        c.button_primary = color(ACCENT);
        c.button_primary_hover = color(ACCENT_HOVER);
        c.button_primary_active = color(ACCENT_ACTIVE);
        c.button_primary_foreground = color(0x0d1a12);
        c.button_secondary = color(NEUTRAL_BUTTON);
        c.button_secondary_hover = color(NEUTRAL_BUTTON_HOVER);
        c.button_secondary_active = color(BORDER);
        c.button_secondary_foreground = color(FOREGROUND);
        c.ring = color(ACCENT);
        c.accent = color(ROW_HOVER);
        c.accent_foreground = color(FOREGROUND);
        c.secondary = color(ROW);
        c.secondary_hover = color(ROW_HOVER);
        c.secondary_active = color(BORDER);
        c.secondary_foreground = color(FOREGROUND);
        c.popover = color(SURFACE);
        c.popover_foreground = color(FOREGROUND);
        c.title_bar = color(BACKGROUND);
        c.title_bar_border = color(BACKGROUND);
        c.danger = color(DANGER);
        c.danger_foreground = color(0xffffff);
        c.selection = color(ACCENT_ACTIVE);
    });
}
