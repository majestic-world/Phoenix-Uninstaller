//! The leftover review, its confirmation and the removal in progress.

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::{Disableable, Icon, IconName, Sizable};
use gpui_kit::*;
use phoenix_app::flow::{
    ItemStatus, Review, confidence_label, kind_label, leftovers_headline, location_label,
    reason_label, success_headline, uninstalled_count,
};
use phoenix_app::format::{format_size, plural};
use phoenix_core::leftovers::{Confidence, FolderContents, LeftoverKind};

use super::{Shell, action_cursor, buttons, dialog, headline, hint, mark, pill, ring};
use crate::theme::{self, color};

/// Indentation of each level of the leftover tree.
const INDENT: f32 = 26.;
const FILES_PER_PAGE: usize = 25;

impl Shell {
    pub(super) fn render_review(&self, review: &Review, cx: &mut Context<Self>) -> Div {
        let uninstalled = uninstalled_count(&review.results);
        if review.scanning() {
            return dialog()
                .child(div().flex_1())
                .child(ring(
                    Some(self.spin_turn),
                    theme::ACCENT,
                    div()
                        .text_color(color(theme::ACCENT))
                        .child(Icon::new(IconName::Search).size(px(40.))),
                ))
                .child(headline("Procurando restos"))
                .child(hint(
                    "Pastas, chaves do registro e atalhos deixados para trás…",
                ))
                .child(div().flex_1());
        }
        if review.is_empty() {
            return dialog()
                .child(div().flex_1())
                .child(mark(Icon::new(IconName::Check), theme::ACCENT))
                .child(headline(success_headline(uninstalled)))
                .child(hint("Nenhum resto foi encontrado."))
                .children((review.results.len() > 1).then(|| self.render_statuses(&review.results)))
                .child(div().flex_1())
                .child(buttons([pill("review-done", "OK", true)
                    .on_click(cx.listener(|this, _, _, cx| this.finish_flow(cx)))]));
        }
        let partial = review.selected_count() > 0 && !review.all_selected();
        let can_remove = review.can_remove();
        dialog()
            .items_start()
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::MEDIUM)
                    .child(leftovers_headline(uninstalled)),
            )
            .children(render_unfinished(review))
            .child(
                div()
                    .id("leftovers")
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_2()
                    .rounded(px(10.))
                    .bg(color(theme::BACKGROUND))
                    .border_1()
                    .border_color(color(theme::BORDER))
                    .child(self.render_tree(review, cx)),
            )
            .child(
                div().w_full().flex().items_center().child(
                    Checkbox::new("select-all")
                        .cursor_pointer()
                        .label("Selecionar tudo")
                        .checked(review.all_selected())
                        .indeterminate(partial)
                        .on_click(cx.listener(|this, _: &bool, _, cx| {
                            if let Some(review) = this.flow.review_mut() {
                                review.select_all();
                            }
                            cx.notify();
                        })),
                ),
            )
            .child(
                div().w_full().flex().justify_center().child(buttons([
                    pill("review-close", "Fechar", false)
                        .tooltip("Volta à lista sem remover nada")
                        .on_click(cx.listener(|this, _, _, cx| this.finish_flow(cx))),
                    pill("remove", &review.remove_label(), true)
                        .cursor(action_cursor(can_remove))
                        .disabled(!can_remove)
                        .on_click(cx.listener(|this, _, _, cx| this.request_removal(cx))),
                ])),
            )
    }

    /// Program and kind nodes aggregate selection; folder previews are read-only siblings.
    fn render_tree(&self, review: &Review, cx: &mut Context<Self>) -> Div {
        let mut rows = Vec::new();
        for (group_index, group) in review.groups().into_iter().enumerate() {
            let indices: Vec<usize> = group
                .sections
                .iter()
                .flat_map(|(_, items)| items.iter().copied())
                .collect();
            let group_open = !self.collapsed.contains(&(group_index, None));
            rows.push(self.render_node(
                review,
                (group_index, None),
                SharedString::from(group.program),
                None,
                indices,
                cx,
            ));
            if !group_open {
                continue;
            }
            for (kind, items) in group.sections {
                let open = !self.collapsed.contains(&(group_index, Some(kind)));
                rows.push(self.render_node(
                    review,
                    (group_index, Some(kind)),
                    SharedString::from(kind_label(kind)),
                    Some(kind),
                    items.clone(),
                    cx,
                ));
                if open {
                    for index in items {
                        rows.push(self.render_leftover(review, index, cx));
                        if let Some(contents) = &review.leftover(index).contents {
                            rows.push(self.render_folder_contents(index, contents, cx));
                        }
                    }
                }
            }
        }
        div().flex().flex_col().children(rows)
    }

    fn render_folder_contents(
        &self,
        index: usize,
        contents: &FolderContents,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let mut preview = div()
            .id(("folder-contents", index))
            .flex()
            .flex_col()
            .flex_none()
            // Nest the preview under the folder name, past its checkbox and icon.
            .pl(px(8. + 6. * INDENT))
            .pr_3()
            .pb_2()
            .text_sm();
        if contents.incomplete {
            preview = preview.child(
                div()
                    .text_color(color(theme::WARNING))
                    .child("Lista parcial: não foi possível ler todo o conteúdo."),
            );
        }
        if contents.files.is_empty() {
            return preview.child(if contents.incomplete {
                "Nenhum arquivo identificado na parte acessível."
            } else {
                "Nenhum arquivo nesta pasta ou em suas subpastas."
            });
        }
        let pages = contents.files.len().div_ceil(FILES_PER_PAGE);
        let page = self
            .folder_pages
            .get(&index)
            .copied()
            .unwrap_or(0)
            .min(pages - 1);
        let start = page * FILES_PER_PAGE;
        let mut previous_parent = None;
        for file in contents.files[start..].iter().take(FILES_PER_PAGE) {
            let parent = file.parent();
            if parent != previous_parent {
                let heading = parent
                    .filter(|path| !path.as_os_str().is_empty())
                    .map_or_else(|| "Nesta pasta".into(), |path| path.display().to_string());
                preview = preview.child(div().font_weight(FontWeight::MEDIUM).child(heading));
                previous_parent = parent;
            }
            if let Some(name) = file.file_name() {
                preview = preview.child(div().pl_3().child(name.to_string_lossy().into_owned()));
            }
        }
        if pages > 1 {
            preview = preview.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        pill(("files-prev", index), "Anterior", false)
                            .disabled(page == 0)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.folder_pages.insert(index, page.saturating_sub(1));
                                cx.notify();
                            })),
                    )
                    .child(format!("Página {} de {pages}", page + 1))
                    .child(
                        pill(("files-next", index), "Próxima", false)
                            .disabled(page + 1 == pages)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.folder_pages.insert(index, page + 1);
                                cx.notify();
                            })),
                    ),
            );
        }
        preview
    }

    /// A program or one of its sections: chevron, checkbox, title and totals.
    fn render_node(
        &self,
        review: &Review,
        key: (usize, Option<LeftoverKind>),
        title: SharedString,
        kind: Option<LeftoverKind>,
        indices: Vec<usize>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let open = !self.collapsed.contains(&key);
        let selected = review.selected_in(&indices);
        let all = selected == indices.len();
        let bytes: u64 = indices
            .iter()
            .filter_map(|&index| review.leftover(index).size)
            .sum();
        let totals = match bytes {
            0 => plural(indices.len(), "item", "itens"),
            bytes => format!(
                "{}, {}",
                plural(indices.len(), "item", "itens"),
                format_size(bytes)
            ),
        };
        let id = SharedString::from(format!("node-{}-{kind:?}", key.0));
        let toggle_open = cx.listener(move |this, _: &ClickEvent, _, cx| {
            if !this.collapsed.remove(&key) {
                this.collapsed.insert(key);
            }
            cx.notify();
        });
        let toggle_items = cx.listener(move |this, _: &bool, _, cx| {
            cx.stop_propagation();
            if let Some(review) = this.flow.review_mut() {
                review.toggle_group(&indices);
            }
            cx.notify();
        });
        tree_row(id.clone(), if kind.is_some() { 1. } else { 0. }, 36.)
            .on_click(toggle_open)
            .child(
                div()
                    .w(px(16.))
                    .flex_none()
                    .text_color(color(theme::MUTED))
                    .child(
                        Icon::new(if open {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .small(),
                    ),
            )
            .child(
                Checkbox::new(SharedString::from(format!("{id}-check")))
                    .checked(all)
                    .indeterminate(selected > 0 && !all)
                    .on_click(toggle_items),
            )
            .children(kind.map(kind_icon))
            .child(
                div()
                    .font_weight(if kind.is_none() {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .child(title),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(color(theme::MUTED))
                    .child(format!("({totals})")),
            )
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
            // The row handles clicks too; keep one toggle per click.
            cx.stop_propagation();
            if let Some(review) = this.flow.review_mut() {
                review.toggle(index);
            }
            cx.notify();
        });
        let confidence_tone = match leftover.confidence {
            Confidence::High => theme::ACCENT,
            Confidence::Medium => theme::WARNING,
            Confidence::Low => theme::MUTED,
        };
        tree_row(SharedString::from(format!("leftover-{index}")), 2., 46.)
            .on_click(toggle)
            .child(div().w(px(16.)).flex_none())
            .child(
                Checkbox::new(("leftover-check", index))
                    .checked(review.is_selected(index))
                    .on_click(check),
            )
            .child(kind_icon(leftover.kind))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .truncate()
                            .text_sm()
                            .child(location_label(&leftover.location)),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_xs()
                            .text_color(color(theme::MUTED))
                            .child(reason_label(leftover.reason)),
                    ),
            )
            .child(
                div()
                    .w(px(54.))
                    .flex_none()
                    .flex()
                    .justify_center()
                    .rounded(px(4.))
                    .border_1()
                    .border_color(color(confidence_tone))
                    .text_xs()
                    .text_color(color(confidence_tone))
                    .child(confidence_label(leftover.confidence)),
            )
            .child(
                div()
                    .w(px(76.))
                    .flex_none()
                    .flex()
                    .justify_end()
                    .text_xs()
                    .text_color(color(theme::MUTED))
                    .child(leftover.size.map(format_size).unwrap_or_default()),
            )
    }

    pub(super) fn render_confirm_removal(&self, review: &Review, cx: &mut Context<Self>) -> Div {
        let mut indices: Vec<usize> = (0..review.len())
            .filter(|&index| review.is_selected(index))
            .collect();
        indices.sort_unstable();
        dialog()
            .child(mark(Icon::empty().path("icons/trash.svg"), theme::ACCENT))
            .child(headline(format!(
                "Remover {}?",
                plural(review.selected_count(), "item", "itens")
            )))
            .child(hint(
                "Arquivos e pastas vão para a Lixeira. Chaves do registro são salvas em um arquivo \
                 .reg antes de serem apagadas. Cada item é verificado de novo antes da remoção.",
            ))
            .child(
                div()
                    .id("confirm-removal-list")
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_2()
                    .rounded(px(10.))
                    .bg(color(theme::BACKGROUND))
                    .flex()
                    .flex_col()
                    .children(indices.into_iter().map(|index| {
                        let leftover = review.leftover(index);
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .px_3()
                            .py_1p5()
                            .child(kind_icon(leftover.kind))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_sm()
                                    .child(location_label(&leftover.location)),
                            )
                    })),
            )
            .child(buttons([
                pill("removal-cancel", "Cancelar", false)
                    .on_click(cx.listener(|this, _, _, cx| this.cancel(cx))),
                pill("removal-confirm", "Remover", true)
                    .on_click(cx.listener(|this, _, _, cx| this.confirm_removal(cx))),
            ]))
    }

    pub(super) fn render_removing(&self, review: &Review) -> Div {
        dialog()
            .child(div().flex_1())
            .child(ring(
                Some(self.spin_turn),
                theme::ACCENT,
                div()
                    .text_color(color(theme::ACCENT))
                    .child(Icon::empty().path("icons/trash.svg").size(px(40.))),
            ))
            .child(headline("Removendo restos"))
            .child(hint(plural(
                review.selected_count(),
                "item selecionado",
                "itens selecionados",
            )))
            .child(div().flex_1())
    }
}

/// Programs of the queue that did not leave the registry, in one muted line each.
fn render_unfinished(review: &Review) -> Option<Div> {
    let lines: Vec<String> = review
        .results
        .iter()
        .filter(|item| {
            !matches!(
                item.status,
                ItemStatus::Removed { .. } | ItemStatus::OrphanToScan
            )
        })
        .map(|item| format!("{}: {}", item.program.name, item.status.label()))
        .collect();
    (!lines.is_empty()).then(|| {
        div()
            .flex()
            .flex_col()
            .text_sm()
            .text_color(color(theme::WARNING))
            .children(lines.into_iter().map(|line| div().child(line)))
    })
}

fn tree_row(id: SharedString, depth: f32, height: f32) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap_3()
        .h(px(height))
        .pl(px(8. + depth * INDENT))
        .pr_3()
        .rounded(px(6.))
        .cursor_pointer()
        .hover(|style| style.bg(color(theme::ROW)))
}

fn kind_icon(kind: LeftoverKind) -> impl IntoElement {
    let icon = match kind {
        LeftoverKind::Folder => IconName::Folder,
        LeftoverKind::File => IconName::File,
        LeftoverKind::RegistryKey => IconName::Settings,
        LeftoverKind::Shortcut => IconName::ExternalLink,
    };
    div()
        .flex_none()
        .text_color(color(theme::MUTED))
        .child(Icon::new(icon).small())
}
