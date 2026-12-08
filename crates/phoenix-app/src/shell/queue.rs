//! The uninstall confirmation and the queue dialogs.

use gpui_kit::component::button::Button;
use gpui_kit::component::{Icon, IconName};
use gpui_kit::*;
use phoenix_app::flow::{
    ItemStatus, QueueItem, confirm_question, queue_focus, success_headline, uninstalled_count,
};
use phoenix_app::format::format_size;
use phoenix_core::inventory::InstalledProgram;

use super::meter::Meter;
use super::progress::{ExternalReading, uninstall_percent};
use super::{Shell, buttons, dialog, headline, hint, mark, pill, ring};
use crate::theme::{self, color};

impl Shell {
    pub(super) fn render_confirm_uninstall(
        &self,
        programs: &[InstalledProgram],
        cx: &mut Context<Self>,
    ) -> Div {
        let programs_view = match programs {
            [program] => self.render_badge(program, false).into_any_element(),
            _ => self.render_program_list(programs).into_any_element(),
        };
        dialog()
            .child(div().flex_1())
            .child(programs_view)
            .child(div().flex_1())
            .child(headline(confirm_question(programs.len())))
            .child(hint(
                "O desinstalador oficial de cada programa será executado, um por vez. \
                 Depois, você escolhe quais restos apagar.",
            ))
            .child(buttons([
                pill("confirm-cancel", "Cancelar", false)
                    .on_click(cx.listener(|this, _, _, cx| this.cancel(cx))),
                pill("confirm-uninstall", "Desinstalar", true)
                    .on_click(cx.listener(|this, _, _, cx| this.confirm_uninstall(cx))),
            ]))
    }

    /// Every selected program, including the ones the filters hide.
    fn render_program_list(&self, programs: &[InstalledProgram]) -> impl IntoElement {
        div()
            .id("confirm-list")
            .w_full()
            .max_h(px(250.))
            .overflow_y_scroll()
            .p_2()
            .rounded(px(10.))
            .bg(color(theme::BACKGROUND))
            .flex()
            .flex_col()
            .gap_1()
            .children(programs.iter().map(|program| {
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .px_4()
                    .py_2()
                    .rounded(px(6.))
                    .child(self.render_icon(program, 24.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(program.name.clone()),
                    )
                    .child(
                        div().text_sm().text_color(color(theme::MUTED)).child(
                            program
                                .size
                                .map(|size| format_size(size.bytes))
                                .unwrap_or_default(),
                        ),
                    )
            }))
    }

    pub(super) fn render_queue(&self, items: &[QueueItem], cx: &mut Context<Self>) -> Div {
        let Some(index) = queue_focus(items) else {
            return self.render_queue_end(items, cx);
        };
        let item = &items[index];
        let name = &item.program.name;
        let (meter, tone, title, detail, actions): (Meter, u32, String, String, Vec<Button>) =
            match &item.status {
                ItemStatus::Waiting => (
                    Meter::Percent(uninstall_percent(index, items.len(), 0)),
                    theme::ACCENT,
                    format!("Aguardando para desinstalar {name}"),
                    "A desinstalação ainda não começou.".to_owned(),
                    Vec::new(),
                ),
                ItemStatus::Running => {
                    let (title, detail) = match self.external_reading {
                        ExternalReading::Awaiting => (
                            format!("Aguardando o desinstalador de {name}"),
                            "Siga as instruções da janela externa, se houver. O desinstalador ainda não informou o progresso.",
                        ),
                        ExternalReading::Measured(100) | ExternalReading::Paused(100) => (
                            format!("Finalizando a desinstalação de {name}"),
                            "Aguardando o desinstalador encerrar para confirmar o resultado.",
                        ),
                        ExternalReading::Measured(_) => (
                            format!("Desinstalando {name}"),
                            "Se o desinstalador abrir uma janela, siga as instruções dela.",
                        ),
                        ExternalReading::Paused(_) => (
                            format!("Aguardando o desinstalador de {name}"),
                            "O anel mantém o último progresso informado.",
                        ),
                    };
                    (
                        Meter::Percent(uninstall_percent(
                            index,
                            items.len(),
                            self.external_reading.percent(),
                        )),
                        theme::ACCENT,
                        title,
                        detail.to_owned(),
                        vec![
                            pill(("finish", index), "Já terminei", false)
                                .tooltip(
                                    "Use quando o desinstalador passou o trabalho para outro \
                                 programa, como o Steam, e a fila não seguiu sozinha.",
                                )
                                .on_click(cx.listener(|this, _, _, _| this.finish_current())),
                        ],
                    )
                }
                ItemStatus::NotConfirmed { .. } => (
                    Meter::Outline,
                    theme::WARNING,
                    format!("{name} continua instalado"),
                    format!(
                        "{}. Se o desinstalador ainda estiver terminando, verifique de novo.",
                        item.status.label()
                    ),
                    vec![
                        pill(("ignore", index), "Ignorar", false)
                            .on_click(cx.listener(move |this, _, _, cx| this.ignore(index, cx))),
                        pill(("recheck", index), "Verificar novamente", true)
                            .on_click(cx.listener(move |this, _, _, cx| this.recheck(index, cx))),
                    ],
                ),
                ItemStatus::UninstallerMissing => (
                    Meter::Outline,
                    theme::WARNING,
                    format!("O desinstalador de {name} não foi encontrado"),
                    "Você pode procurar os restos dele mesmo assim.".to_owned(),
                    vec![
                        pill(("ignore", index), "Ignorar", false)
                            .on_click(cx.listener(move |this, _, _, cx| this.ignore(index, cx))),
                        pill(("scan", index), "Procurar restos", true).on_click(
                            cx.listener(move |this, _, _, cx| this.scan_orphan(index, cx)),
                        ),
                    ],
                ),
                // `queue_focus` never points at a settled item.
                ItemStatus::Removed { .. }
                | ItemStatus::OrphanToScan
                | ItemStatus::Failed { .. }
                | ItemStatus::Ignored => (
                    Meter::Outline,
                    status_tone(&item.status),
                    name.clone(),
                    item.status.label(),
                    Vec::new(),
                ),
            };
        dialog()
            .child(div().flex_1())
            .child(ring(meter, tone, self.render_badge(&item.program, true)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_2()
                    .child(headline(title))
                    .child(hint(detail)),
            )
            .children((items.len() > 1).then(|| {
                div()
                    .text_xs()
                    .text_color(color(theme::MUTED))
                    .child(format!("Programa {} de {}", index + 1, items.len()))
            }))
            .child(div().flex_1())
            .child(buttons(actions))
    }

    /// The queue settled with nothing to scan: no program left the registry.
    fn render_queue_end(&self, items: &[QueueItem], cx: &mut Context<Self>) -> Div {
        let uninstalled = uninstalled_count(items);
        let (icon, tone) = if uninstalled == 0 {
            (
                Icon::empty().path("icons/triangle-alert.svg"),
                theme::WARNING,
            )
        } else {
            (Icon::new(IconName::Check), theme::ACCENT)
        };
        dialog()
            .child(div().flex_1())
            .child(mark(icon, tone))
            .child(headline(success_headline(uninstalled)))
            .child(self.render_statuses(items))
            .child(div().flex_1())
            .child(buttons([pill("queue-done", "OK", true)
                .on_click(cx.listener(|this, _, _, cx| this.finish_flow(cx)))]))
    }

    /// How each program of the queue ended.
    pub(super) fn render_statuses(&self, items: &[QueueItem]) -> impl IntoElement {
        div()
            .id("statuses")
            .w_full()
            .max_h(px(170.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_1()
            .children(items.iter().map(|item| {
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_4()
                    .py_2()
                    .rounded(px(6.))
                    .bg(color(theme::ROW))
                    .child(self.render_icon(&item.program, 20.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(item.program.name.clone()),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(color(status_tone(&item.status)))
                            .child(item.status.label()),
                    )
            }))
    }
}

pub(super) fn status_tone(status: &ItemStatus) -> u32 {
    match status {
        ItemStatus::Removed { .. } => theme::ACCENT,
        ItemStatus::NotConfirmed { .. } | ItemStatus::UninstallerMissing => theme::WARNING,
        ItemStatus::Failed { .. } => theme::DANGER,
        ItemStatus::Running => theme::FOREGROUND,
        ItemStatus::Waiting | ItemStatus::OrphanToScan | ItemStatus::Ignored => theme::MUTED,
    }
}
