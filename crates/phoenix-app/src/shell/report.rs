//! The removal report.

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Icon, IconName, Sizable};
use gpui_kit::*;
use phoenix_app::flow::{location_label, report_summary, result_label};
use phoenix_core::removal::{RemovalReport, RemovalResult};

use super::Shell;
use crate::theme::{self, color};

impl Shell {
    pub(super) fn render_report(
        &self,
        report: &RemovalReport,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let recycled = report.items.iter().any(|(item, result)| {
            *result == RemovalResult::Removed
                && matches!(item.location, phoenix_core::leftovers::Location::Path(_))
        });
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .px_6()
            .pb_6()
            .gap_4()
            .child(
                div()
                    .text_2xl()
                    .font_weight(FontWeight::BOLD)
                    .child("Limpeza concluída"),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .children(
                        report_summary(report)
                            .into_iter()
                            .map(|line| div().child(line)),
                    )
                    .children(recycled.then(|| {
                        div()
                            .text_sm()
                            .text_color(color(theme::MUTED))
                            .child("Arquivos e pastas removidos estão na Lixeira.")
                    }))
                    .children(report.backup_folder.as_ref().map(|folder| {
                        div()
                            .text_sm()
                            .text_color(color(theme::MUTED))
                            .child(format!("Backups do registro: {}", folder.display()))
                    })),
            )
            .child(
                div()
                    .id("report")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_3()
                    .rounded(px(10.))
                    .bg(color(theme::SURFACE))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .children(report.items.iter().map(|(item, result)| {
                        let (icon, tone) = match result {
                            RemovalResult::Removed | RemovalResult::Unlinked => {
                                (IconName::CircleCheck, theme::ACCENT)
                            }
                            RemovalResult::AlreadyGone => (IconName::CircleCheck, theme::MUTED),
                            RemovalResult::Refused(_) => (IconName::Ban, theme::WARNING),
                            RemovalResult::Failed(_) => (IconName::CircleX, theme::DANGER),
                        };
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .px_4()
                            .py_2()
                            .rounded(px(6.))
                            .bg(color(theme::ROW))
                            .child(div().text_color(color(tone)).child(Icon::new(icon).small()))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .child(location_label(&item.location)),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(color(tone))
                                    .child(result_label(result)),
                            )
                    })),
            )
            .child(
                div().flex().justify_end().child(
                    Button::new("report-done")
                        .primary()
                        .large()
                        .w(px(200.))
                        .label("Concluir")
                        .on_click(cx.listener(|this, _, _, cx| this.finish_flow(cx))),
                ),
            )
    }
}
