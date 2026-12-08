//! Uninstall confirmation and the queue screen.

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Icon, IconName, Sizable};
use gpui_kit::*;
use phoenix_app::flow::{ItemStatus, QueueItem, Screen};
use phoenix_app::format::plural;
use phoenix_core::inventory::InstalledProgram;

use super::{Shell, modal};
use crate::theme::{self, color};

impl Shell {
    pub(super) fn render_confirm_uninstall(
        &self,
        programs: &[InstalledProgram],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let title = format!(
            "Desinstalar {}?",
            plural(programs.len(), "programa", "programas")
        );
        modal(
            card()
                .w(px(500.))
                .child(div().text_xl().font_weight(FontWeight::BOLD).child(title))
                .child(div().text_sm().text_color(color(theme::MUTED)).child(
                    "O desinstalador oficial de cada programa será executado, um por vez. \
                     Depois, os restos encontrados serão listados para você escolher o que apagar.",
                ))
                .child(
                    div()
                        .id("confirm-list")
                        .max_h(px(260.))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .children(programs.iter().map(|program| {
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .px_3()
                                .py_2()
                                .rounded(px(6.))
                                .bg(color(theme::ROW))
                                .child(self.render_icon(program))
                                .child(div().min_w_0().truncate().child(program.name.clone()))
                        })),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_3()
                        .child(
                            Button::new("confirm-cancel")
                                .outline()
                                .label("Cancelar")
                                .on_click(cx.listener(|this, _, _, cx| this.cancel(cx))),
                        )
                        .child(
                            Button::new("confirm-uninstall")
                                .primary()
                                .label("Desinstalar")
                                .on_click(cx.listener(|this, _, _, cx| this.confirm_uninstall(cx))),
                        ),
                ),
        )
    }

    pub(super) fn render_queue(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let Screen::Queue(items) = self.flow.screen() else {
            return div().into_any_element();
        };
        let complete = self.flow.queue_complete();
        let title = if complete {
            "Desinstalação concluída"
        } else {
            "Desinstalando"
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
            .child(
                div()
                    .id("queue")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_3()
                    .rounded(px(10.))
                    .bg(color(theme::SURFACE))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children(
                        items
                            .iter()
                            .enumerate()
                            .map(|(index, item)| self.render_queue_item(index, item, cx)),
                    ),
            )
            .child(div().flex().justify_end().children(complete.then(|| {
                Button::new("queue-done")
                    .primary()
                    .large()
                    .w(px(200.))
                    .label("Concluir")
                    .on_click(cx.listener(|this, _, _, cx| this.finish_flow(cx)))
            })))
            .into_any_element()
    }

    fn render_queue_item(&self, index: usize, item: &QueueItem, cx: &mut Context<Self>) -> Div {
        let status_color = match &item.status {
            ItemStatus::Removed { .. } => theme::ACCENT,
            ItemStatus::NotConfirmed { .. } | ItemStatus::UninstallerMissing => theme::WARNING,
            ItemStatus::Failed { .. } => theme::DANGER,
            ItemStatus::Running => theme::FOREGROUND,
            ItemStatus::Waiting | ItemStatus::OrphanToScan | ItemStatus::Ignored => theme::MUTED,
        };
        let actions = match &item.status {
            ItemStatus::Running => vec![action(
                "finish",
                index,
                "Já terminei",
                cx.listener(|this, _, _, _| this.finish_current()),
            )],
            ItemStatus::NotConfirmed { .. } => vec![
                action(
                    "recheck",
                    index,
                    "Verificar novamente",
                    cx.listener(move |this, _, _, cx| this.recheck(index, cx)),
                ),
                action(
                    "ignore",
                    index,
                    "Ignorar",
                    cx.listener(move |this, _, _, cx| this.ignore(index, cx)),
                ),
            ],
            ItemStatus::UninstallerMissing => vec![
                action(
                    "scan",
                    index,
                    "Procurar restos",
                    cx.listener(move |this, _, _, cx| this.scan_orphan(index, cx)),
                ),
                action(
                    "ignore",
                    index,
                    "Ignorar",
                    cx.listener(move |this, _, _, cx| this.ignore(index, cx)),
                ),
            ],
            _ => Vec::new(),
        };
        div()
            .flex()
            .items_center()
            .gap_4()
            .px_4()
            .py_3()
            .rounded(px(6.))
            .bg(color(theme::ROW))
            .child(self.render_icon(&item.program))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().truncate().child(item.program.name.clone()))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .text_sm()
                            .text_color(color(status_color))
                            .children(
                                (item.status == ItemStatus::Running)
                                    .then(|| Icon::new(IconName::LoaderCircle).small()),
                            )
                            .child(item.status.label()),
                    ),
            )
            .child(div().flex().gap_2().children(actions))
    }
}

fn action(
    id: &'static str,
    index: usize,
    label: &'static str,
    handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Button {
    Button::new((id, index))
        .outline()
        .small()
        .label(label)
        .on_click(handler)
}

/// A dialog card.
fn card() -> Div {
    div()
        .p_6()
        .rounded(px(12.))
        .bg(color(theme::SURFACE))
        .border_1()
        .border_color(color(theme::BORDER))
        .flex()
        .flex_col()
        .gap_4()
}
