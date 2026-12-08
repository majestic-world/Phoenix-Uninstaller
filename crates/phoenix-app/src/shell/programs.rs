//! The programs screen: toolbar, list and side panel.

use std::ops::Range;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::menu::{DropdownMenu, PopupMenu, PopupMenuItem};
use gpui_kit::component::scroll::{Scrollbar, ScrollbarMode};
use gpui_kit::component::{Disableable, Icon, IconName, Sizable};
use gpui_kit::*;
use phoenix_app::format::{format_date, format_size, or_dash};
use phoenix_app::model::{DateFilter, ProgramList, SizeFilter, SortOrder};
use phoenix_core::inventory::InstalledProgram;

use super::{CONTENT_INSET, Shell, action_cursor, centered_message};
use crate::theme::{self, color};

const ROW_HEIGHT: f32 = 60.;
const LIST_GUTTER: Pixels = px(4.);

impl Shell {
    pub(super) fn render_programs(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .px(CONTENT_INSET)
            .pt_5()
            .pb_8()
            .gap_6()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_10()
                    .child(
                        div()
                            .text_2xl()
                            .font_weight(FontWeight::BOLD)
                            .child("Programas"),
                    )
                    .child(self.render_toolbar(cx)),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .gap_6()
                    .p_4()
                    .rounded(px(12.))
                    .bg(color(theme::SURFACE))
                    .child(div().flex_1().min_w_0().child(self.render_list(window, cx)))
                    .child(self.render_side_panel(cx)),
            )
    }

    fn render_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let entity = cx.entity();
        div()
            .flex_1()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x_4()
            .gap_y_2()
            .child(filter_menu(
                "size-filter",
                "Tamanho",
                self.list.size_filter(),
                &SizeFilter::ALL,
                SizeFilter::label,
                entity.clone(),
                |list, value| list.set_size_filter(value),
            ))
            .child(filter_menu(
                "date-filter",
                "Data",
                self.list.date_filter(),
                &DateFilter::ALL,
                DateFilter::label,
                entity.clone(),
                |list, value| list.set_date_filter(value),
            ))
            .child(filter_menu(
                "sort",
                "Ordenar por",
                self.list.sort(),
                &SortOrder::ALL,
                SortOrder::label,
                entity,
                |list, value| list.set_sort(value),
            ))
            .child(
                Button::new("refresh-programs")
                    .outline()
                    .rounded_full()
                    .ml_auto()
                    .px_4()
                    .label(if self.loading {
                        "Atualizando…"
                    } else {
                        "Atualizar lista"
                    })
                    .tooltip("Procurar novamente os programas instalados")
                    .cursor(action_cursor(!self.loading))
                    .disabled(self.loading)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.reload(cx);
                        cx.notify();
                    })),
            )
    }

    fn render_list(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        if self.loading {
            return render_loading_rows(window.viewport_size().height).into_any_element();
        }
        if let Some(error) = &self.error {
            return centered_message(format!(
                "Não foi possível ler os programas instalados: {error}"
            ));
        }
        if self.list.visible_len() == 0 {
            return centered_message("Nenhum programa corresponde à busca e aos filtros.");
        }
        div()
            .relative()
            .size_full()
            .pr(Scrollbar::width() + LIST_GUTTER)
            .child(
                uniform_list(
                    "programs",
                    self.list.visible_len(),
                    cx.processor(|this, range: Range<usize>, _window, cx| {
                        range
                            .map(|index| this.render_row(this.list.visible_at(index), cx))
                            .collect::<Vec<_>>()
                    }),
                )
                .track_scroll(&self.program_scroll)
                .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .right_0()
                    .bottom_0()
                    .w(Scrollbar::width())
                    .child(
                        Scrollbar::vertical(&self.program_scroll)
                            .viewport_from_layout()
                            .mode(ScrollbarMode::Always),
                    ),
            )
            .into_any_element()
    }

    fn render_row(&self, program: &InstalledProgram, cx: &mut Context<Self>) -> Div {
        let id = program.id.clone();
        let selected = self.list.is_selected(&id);
        let toggle = {
            let id = id.clone();
            cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.list.toggle(&id);
                cx.notify();
            })
        };
        let check = {
            let id = id.clone();
            cx.listener(move |this, _: &bool, _, cx| {
                // The row handles clicks too; keep one toggle per click.
                cx.stop_propagation();
                this.list.toggle(&id);
                cx.notify();
            })
        };
        let uninstall_one = {
            let program = program.clone();
            cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.request_uninstall(vec![program.clone()], cx);
            })
        };
        row_slot().child(
            row_body()
                .id(SharedString::from(format!("row-{id}")))
                .cursor_pointer()
                .hover(|style| style.bg(color(theme::ROW_HOVER)))
                .on_click(toggle)
                .child(
                    Checkbox::new(SharedString::from(format!("check-{id}")))
                        .checked(selected)
                        .on_click(check),
                )
                .child(self.render_icon(program, 28.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(program.name.clone()),
                )
                .child(value_cell(or_dash(
                    program.size.map(|size| size.bytes),
                    format_size,
                )))
                .child(value_cell(or_dash(program.install_date, format_date)))
                .child(
                    Button::new(SharedString::from(format!("trash-{id}")))
                        .cursor_pointer()
                        .ghost()
                        .small()
                        .icon(
                            Icon::empty()
                                .path("icons/trash.svg")
                                .text_color(color(theme::ACCENT)),
                        )
                        .tooltip("Desinstalar")
                        .on_click(uninstall_one),
                ),
        )
    }

    fn render_side_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let can_uninstall = !self.loading && self.error.is_none() && self.list.can_uninstall();
        div()
            .w(px(300.))
            .flex_none()
            .flex()
            .flex_col()
            .items_center()
            .gap_6()
            .pt_10()
            .pb_2()
            .child(
                div()
                    .size(px(72.))
                    .rounded_full()
                    .border_2()
                    .border_color(color(theme::ACCENT))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(color(theme::ACCENT))
                    .child(Icon::new(IconName::LayoutDashboard).large()),
            )
            .child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::BOLD)
                    .text_color(color(theme::ACCENT))
                    .text_center()
                    .child(if self.loading {
                        "Carregando programas…".to_owned()
                    } else if self.error.is_some() {
                        "Programas indisponíveis".to_owned()
                    } else {
                        self.list.count_label()
                    }),
            )
            .children((!self.loading && self.error.is_none()).then(|| self.render_recent()))
            .child(div().flex_1())
            .child(
                Button::new("uninstall")
                    .primary()
                    .large()
                    .rounded_full()
                    .w(px(220.))
                    .label(self.list.uninstall_label())
                    .cursor(action_cursor(can_uninstall))
                    .disabled(!can_uninstall)
                    .on_click(cx.listener(|this, _, _, cx| {
                        let selected = this.list.selected().cloned().collect();
                        this.request_uninstall(selected, cx);
                    })),
            )
    }

    fn render_recent(&self) -> impl IntoElement {
        div()
            .w_full()
            .px_5()
            .py_4()
            .rounded(px(10.))
            .bg(color(theme::ROW))
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .text_center()
                    .pb_1()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Instalado recentemente"),
            )
            .children(self.list.recent().map(|(program, label)| {
                div()
                    .flex()
                    .gap_2()
                    .text_sm()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(program.name.clone()),
                    )
                    .child(div().text_color(color(theme::MUTED)).child(label))
            }))
    }
}

/// A pill button showing `title: current` that opens a menu with every option checked or not.
fn filter_menu<T: Copy + PartialEq + 'static>(
    id: &'static str,
    title: &'static str,
    current: T,
    options: &'static [T],
    label: fn(T) -> &'static str,
    entity: Entity<Shell>,
    apply: fn(&mut ProgramList, T),
) -> impl IntoElement {
    Button::new(id)
        .cursor_pointer()
        .outline()
        .rounded_full()
        .px_4()
        .label(format!("{title}: {}", label(current)))
        .icon(IconName::ChevronDown)
        .dropdown_menu(move |menu: PopupMenu, _, _| {
            options.iter().fold(menu, |menu, &option| {
                let entity = entity.clone();
                menu.item(
                    PopupMenuItem::new(label(option))
                        .checked(option == current)
                        .on_click(move |_, _, cx| {
                            entity.update(cx, |shell, cx| {
                                apply(&mut shell.list, option);
                                shell
                                    .program_scroll
                                    .scroll_to_item_strict(0, ScrollStrategy::Top);
                                cx.notify();
                            });
                        }),
                )
            })
        })
}

fn row_slot() -> Div {
    div().h(px(ROW_HEIGHT)).w_full().flex_none().pb(px(6.))
}

fn row_body() -> Div {
    div()
        .size_full()
        .flex()
        .items_center()
        .gap_5()
        .px_5()
        .rounded(px(8.))
        .bg(color(theme::ROW))
}

fn render_loading_rows(window_height: Pixels) -> Div {
    // The window height is an upper bound; clip the placeholders to the list.
    let rows = (f32::from(window_height) / ROW_HEIGHT).ceil() as usize;
    let name_widths = [160., 118., 204., 144.];
    div()
        .size_full()
        .flex()
        .flex_col()
        .overflow_hidden()
        .pr(Scrollbar::width() + LIST_GUTTER)
        .children((0..rows).map(|index| {
            row_slot().child(
                row_body()
                    .child(placeholder(16., 16.))
                    .child(placeholder(28., 28.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .child(placeholder(name_widths[index % name_widths.len()], 12.)),
                    )
                    .child(value_cell(placeholder(52., 10.)))
                    .child(value_cell(placeholder(76., 10.)))
                    .child(placeholder(24., 16.)),
            )
        }))
}

fn placeholder(width: f32, height: f32) -> Div {
    div()
        .w(px(width))
        .h(px(height))
        .flex_none()
        .rounded(px(4.))
        .bg(color(theme::BORDER))
}

fn value_cell(content: impl IntoElement) -> Div {
    div()
        .w(px(110.))
        .flex_none()
        .flex()
        .items_center()
        .justify_end()
        .text_color(color(theme::MUTED))
        .child(content)
}
