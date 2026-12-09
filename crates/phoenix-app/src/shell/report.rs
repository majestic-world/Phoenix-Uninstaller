//! The dialog that ends a flow with a removal.

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Icon, IconName, Sizable};
use gpui_kit::*;
use phoenix_app::flow::{
    REBOOT_NOTE, Report, location_label, reboot_required, removal_totals, removed_size_label,
    report_headline, report_summary, result_label, uninstalled_count,
};
use phoenix_app::format::format_size;
use phoenix_core::leftovers::Location;
use phoenix_core::removal::RemovalResult;

use super::{Shell, buttons, dialog, headline, hint, mark, pill};
use crate::theme::{self, color};

impl Shell {
    pub(super) fn render_report(&self, report: &Report, cx: &mut Context<Self>) -> Div {
        let uninstalled = uninstalled_count(&report.results);
        let totals = removal_totals(&report.removal);
        let problems = report.removal.items.iter().any(|(_, result)| {
            matches!(result, RemovalResult::Refused(_) | RemovalResult::Failed(_))
        });
        let recycled = report.removal.items.iter().any(|(item, result)| {
            *result == RemovalResult::Removed && matches!(item.location, Location::Path(_))
        });
        let (icon, tone) = if problems {
            (
                Icon::empty().path("icons/triangle-alert.svg"),
                theme::WARNING,
            )
        } else {
            (Icon::new(IconName::Check), theme::ACCENT)
        };
        let files = match totals.bytes {
            0 => totals.paths.to_string(),
            bytes => format_size(bytes),
        };
        let mut cards = Vec::new();
        if uninstalled > 0 {
            cards.push(stat_card(
                "icons/package-check.svg",
                uninstalled.to_string(),
                "Programas",
            ));
        }
        cards.push(stat_card(
            "icons/database-check.svg",
            totals.registry_entries.to_string(),
            "Entradas do registro",
        ));
        cards.push(stat_card(
            "icons/folder-check.svg",
            files,
            "Arquivos e pastas",
        ));

        let mut notes = Vec::new();
        if problems {
            notes.push(report_summary(&report.removal).join(" · "));
        }
        if reboot_required(&report.results) {
            notes.push(REBOOT_NOTE.to_owned());
        }
        if recycled {
            notes.push("Arquivos e pastas removidos estão na Lixeira.".to_owned());
        }
        if let Some(folder) = &report.removal.backup_folder {
            notes.push(format!("Backups do registro: {}", folder.display()));
        }

        dialog()
            .child(mark(icon, tone))
            .child(headline(report_headline(uninstalled)))
            .child(hint(removed_size_label(
                &report.results,
                Some(&report.removal),
            )))
            // The details take the cards' place; the dialog keeps its size.
            .children(
                (!self.show_details).then(|| div().flex().justify_center().gap_4().children(cards)),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_1()
                    .children(notes.into_iter().map(|note| hint(note).truncate())),
            )
            .child(
                Button::new("report-details")
                    .cursor_pointer()
                    .ghost()
                    .small()
                    .label(if self.show_details {
                        "Ocultar detalhes"
                    } else {
                        "Ver detalhes"
                    })
                    .icon(if self.show_details {
                        IconName::ChevronUp
                    } else {
                        IconName::ChevronDown
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show_details = !this.show_details;
                        cx.notify();
                    })),
            )
            .child(if self.show_details {
                render_details(report).into_any_element()
            } else {
                div().flex_1().into_any_element()
            })
            .child(buttons([pill("report-done", "OK", true)
                .on_click(cx.listener(|this, _, _, cx| this.finish_flow(cx)))]))
    }
}

fn stat_card(icon: &'static str, value: String, label: &'static str) -> Div {
    div()
        .w(px(150.))
        .py_5()
        .rounded(px(12.))
        .bg(color(theme::BACKGROUND))
        .border_1()
        .border_color(color(theme::BORDER))
        .flex()
        .flex_col()
        .items_center()
        .gap_1()
        .child(
            div()
                .mb_1()
                .text_color(color(theme::MUTED))
                .child(Icon::empty().path(icon).size(px(30.))),
        )
        .child(
            div()
                .text_xl()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(color(theme::ACCENT))
                .child(value),
        )
        .child(div().text_xs().text_color(color(theme::MUTED)).child(label))
}

/// Every item of the removal with its result.
fn render_details(report: &Report) -> impl IntoElement {
    div()
        .id("report-items")
        .w_full()
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .p_2()
        .rounded(px(10.))
        .bg(color(theme::BACKGROUND))
        .flex()
        .flex_col()
        .children(report.removal.items.iter().map(|(item, result)| {
            let (icon, tone) = match result {
                RemovalResult::Removed | RemovalResult::Unlinked => {
                    (IconName::CircleCheck, theme::ACCENT)
                }
                RemovalResult::DeletedPermanently => (IconName::CircleCheck, theme::WARNING),
                RemovalResult::AlreadyGone => (IconName::CircleCheck, theme::MUTED),
                RemovalResult::Refused(_) => (IconName::Ban, theme::WARNING),
                RemovalResult::Failed(_) => (IconName::CircleX, theme::DANGER),
            };
            div()
                .flex()
                .items_center()
                .gap_3()
                .px_3()
                .py_1p5()
                .text_sm()
                .child(div().text_color(color(tone)).child(Icon::new(icon).small()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(location_label(&item.location)),
                )
                .child(div().text_color(color(tone)).child(result_label(result)))
        }))
}
