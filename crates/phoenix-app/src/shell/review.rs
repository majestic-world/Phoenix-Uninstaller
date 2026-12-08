//! The leftover review screen.

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::{Disableable, Icon, IconName, Sizable};
use gpui_kit::*;
use phoenix_app::flow::{Review, confidence_label, kind_label, location_label, reason_label};
use phoenix_app::format::{format_size, plural};
use phoenix_core::leftovers::{Confidence, LeftoverKind};

use super::{Shell, card, centered_message, modal};
use crate::theme::{self, color};

impl Shell {
    /// `removing`: the selected items are being removed; the screen is read-only.
    pub(super) fn render_review(
        &self,
        review: &Review,
        removing: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let title = if review.scanning() {
            "Procurando restos"
        } else {
            "Restos encontrados"
        };
        let body = if removing {
            centered_message("Removendo os itens selecionados…")
        } else if review.scanning() {
            centered_message("Procurando pastas, chaves de registro e atalhos deixados para trás…")
        } else if review.is_empty() {
            centered_message("Nenhum resto encontrado.")
        } else {
            self.render_leftovers(review, cx).into_any_element()
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .px_6()
            .pb_6()
            .gap_4()
            .child(div().text_2xl().font_weight(FontWeight::BOLD).child(title))
            .child(render_results(review))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .p_3()
                    .rounded(px(10.))
                    .bg(color(theme::SURFACE))
                    .child(body),
            )
            .child(self.render_review_footer(review, removing, cx))
    }

    fn render_leftovers(&self, review: &Review, cx: &mut Context<Self>) -> impl IntoElement {
        let mut groups = Vec::new();
        for group in review.groups() {
            let mut sections = Vec::new();
            for (kind, items) in group.sections {
                let mut rows = Vec::with_capacity(items.len());
                for &index in &items {
                    rows.push(self.render_leftover(review, index, cx));
                }
                sections.push(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .text_sm()
                                .text_color(color(theme::MUTED))
                                .child(format!("{} ({})", kind_label(kind), items.len())),
                        )
                        .children(rows),
                );
            }
            groups.push(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(group.program),
                    )
                    .children(sections),
            );
        }
        div()
            .id("leftovers")
            .size_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_4()
            .children(groups)
    }

    fn render_leftover(
        &self,
        review: &Review,
        index: usize,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let leftover = review.leftover(index);
        let toggle = cx.listener(move |this, _: &ClickEvent, _, cx| {
            if let Some(review) = this.flow.review_mut() {
                review.toggle(index);
            }
            cx.notify();
        });
        let check = cx.listener(move |this, _: &bool, _, cx| {
            cx.stop_propagation();
            if let Some(review) = this.flow.review_mut() {
                review.toggle(index);
            }
            cx.notify();
        });
        let icon = match leftover.kind {
            LeftoverKind::Folder => IconName::Folder,
            LeftoverKind::File => IconName::File,
            LeftoverKind::RegistryKey => IconName::Settings,
            LeftoverKind::Shortcut => IconName::ExternalLink,
        };
        let confidence_color = match leftover.confidence {
            Confidence::High => theme::ACCENT,
            Confidence::Medium => theme::WARNING,
            Confidence::Low => theme::MUTED,
        };
        div()
            .id(("leftover", index))
            .flex()
            .items_center()
            .gap_3()
            .px_4()
            .py_2()
            .rounded(px(6.))
            .bg(color(theme::ROW))
            .hover(|style| style.bg(color(theme::ROW_HOVER)))
            .on_click(toggle)
            .child(
                Checkbox::new(("leftover-check", index))
                    .checked(review.is_selected(index))
                    .on_click(check),
            )
            .child(
                div()
                    .text_color(color(theme::MUTED))
                    .child(Icon::new(icon).small()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(div().truncate().child(location_label(&leftover.location)))
                    .child(
                        div()
                            .text_xs()
                            .text_color(color(theme::MUTED))
                            .child(reason_label(leftover.reason)),
                    ),
            )
            .child(
                div()
                    .w(px(60.))
                    .flex()
                    .justify_center()
                    .px_2()
                    .rounded(px(4.))
                    .border_1()
                    .border_color(color(confidence_color))
                    .text_xs()
                    .text_color(color(confidence_color))
                    .child(confidence_label(leftover.confidence)),
            )
            .child(
                div()
                    .w(px(90.))
                    .flex()
                    .justify_end()
                    .text_sm()
                    .text_color(color(theme::MUTED))
                    .child(leftover.size.map(format_size).unwrap_or_default()),
            )
    }

    fn render_review_footer(
        &self,
        review: &Review,
        removing: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let ready = !review.scanning() && !removing;
        div()
            .flex()
            .items_center()
            .gap_3()
            .children((ready && !review.is_empty()).then(|| {
                Button::new("select-all")
                    .outline()
                    .label(if review.all_selected() {
                        "Limpar seleção"
                    } else {
                        "Selecionar tudo"
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(review) = this.flow.review_mut() {
                            review.select_all();
                        }
                        cx.notify();
                    }))
            }))
            .child(div().flex_1())
            .child(
                Button::new("review-done")
                    .outline()
                    .large()
                    .label("Concluir")
                    .disabled(!ready)
                    .on_click(cx.listener(|this, _, _, cx| this.finish_flow(cx))),
            )
            .children((ready && !review.is_empty()).then(|| {
                Button::new("remove")
                    .primary()
                    .large()
                    .label(review.remove_label())
                    .disabled(!review.can_remove())
                    .on_click(cx.listener(|this, _, _, cx| this.request_removal(cx)))
            }))
    }
}

impl Shell {
    pub(super) fn render_confirm_removal(
        &self,
        review: &Review,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let count = review.selected_count();
        let title = format!("Remover {}?", plural(count, "item", "itens"));
        let mut indices: Vec<usize> = (0..review.len())
            .filter(|&index| review.is_selected(index))
            .collect();
        indices.sort_unstable();
        modal(
            card()
                .w(px(620.))
                .child(div().text_xl().font_weight(FontWeight::BOLD).child(title))
                .child(div().text_sm().text_color(color(theme::MUTED)).child(
                    "Arquivos e pastas vão para a Lixeira. Chaves do registro são salvas em um \
                     arquivo .reg antes de serem apagadas. Cada item é verificado de novo antes da remoção.",
                ))
                .child(
                    div()
                        .id("confirm-removal-list")
                        .max_h(px(260.))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .children(indices.into_iter().map(|index| {
                            div()
                                .px_3()
                                .py_2()
                                .rounded(px(6.))
                                .bg(color(theme::ROW))
                                .text_sm()
                                .truncate()
                                .child(location_label(&review.leftover(index).location))
                        })),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_3()
                        .child(
                            Button::new("removal-cancel")
                                .outline()
                                .label("Cancelar")
                                .on_click(cx.listener(|this, _, _, cx| this.cancel(cx))),
                        )
                        .child(
                            Button::new("removal-confirm")
                                .primary()
                                .label("Remover")
                                .on_click(cx.listener(|this, _, _, cx| this.confirm_removal(cx))),
                        ),
                ),
        )
    }
}

/// One line per program of the queue with how it ended.
fn render_results(review: &Review) -> impl IntoElement {
    div()
        .flex()
        .flex_wrap()
        .gap_2()
        .children(review.results.iter().map(|item| {
            div()
                .px_3()
                .py_1()
                .rounded(px(6.))
                .bg(color(theme::SURFACE))
                .text_sm()
                .child(format!("{} · {}", item.program.name, item.status.label()))
        }))
}
