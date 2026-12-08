use std::f32::consts::TAU;

use gpui_kit::component::Icon;
use gpui_kit::*;

use super::RING;
use crate::theme::{self, color};

const RING_ARC: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 184 184" fill="none" stroke="currentColor" stroke-width="4" stroke-linecap="round"><path d="M92 2 A90 90 0 0 1 182 92"/></svg>"#;

pub(super) enum Meter {
    Indeterminate(f32),
    Percent(u8),
    Outline,
}

pub(super) fn ring(mode: Meter, tone: u32, content: impl IntoElement) -> Div {
    // A full border has no seam at twelve o'clock; zero shows just the track.
    let track_color = match mode {
        Meter::Outline | Meter::Percent(100..) => tone,
        _ => theme::RING_TRACK,
    };
    let track = div()
        .absolute()
        .inset_0()
        .rounded_full()
        .border_4()
        .border_color(color(track_color));
    let base = div()
        .relative()
        .flex_none()
        .size(px(RING))
        .flex()
        .items_center()
        .justify_center()
        .child(track);
    let base = match mode {
        Meter::Indeterminate(turn) => base.child(
            div().absolute().inset_0().child(
                Icon::empty()
                    .data(RING_ARC)
                    .size(px(RING))
                    .text_color(color(tone))
                    .rotate(percentage(turn)),
            ),
        ),
        Meter::Percent(percent @ 1..=99) => base.child(progress_arc(percent, tone)),
        Meter::Percent(_) | Meter::Outline => base,
    };
    base.child(content)
}

fn progress_arc(percent: u8, tone: u32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let stroke = px(4.);
            let radius = (bounds.size.width.min(bounds.size.height) - stroke) / 2.;
            let center = bounds.center();
            let (sin, cos) = (TAU * f32::from(percent) / 100.).sin_cos();
            let mut arc = PathBuilder::stroke(stroke);
            arc.move_to(point(center.x, center.y - radius));
            arc.arc_to(
                point(radius, radius),
                px(0.),
                percent > 50,
                true,
                point(center.x + radius * sin, center.y - radius * cos),
            );
            if let Ok(path) = arc.build() {
                window.paint_path(path, color(tone));
            }
        },
    )
    .absolute()
    .size_full()
}
