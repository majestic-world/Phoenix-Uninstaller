//! Root view: title bar and the programs screen.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu, PopupMenu, PopupMenuItem};
use gpui_kit::component::{Disableable, Icon, IconName, Sizable, TitleBar};
use gpui_kit::*;
use phoenix_app::format::{format_date, format_size, or_dash};
use phoenix_app::model::{DateFilter, ProgramList, SizeFilter, SortOrder};
use phoenix_core::date::Date;
use phoenix_core::env::Environment;
use phoenix_core::inventory::{
    IconImage, IconSource, InstalledProgram, compute_size, load_icon, load_programs,
};

use crate::theme::{self, color};

const ROW_HEIGHT: f32 = 50.;
/// Icons are extracted larger than drawn so they stay crisp on scaled displays.
const ICON_PIXELS: u32 = 48;

pub struct Shell {
    env: Option<Arc<Environment>>,
    list: ProgramList,
    loading: bool,
    error: Option<SharedString>,
    search: Entity<InputState>,
    icons: HashMap<IconSource, Option<Arc<RenderImage>>>,
    /// Icon and size loading for the current inventory; dropping it cancels the work.
    background: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl Shell {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Pesquisar todos os programas instalados")
        });
        let subscription = cx.subscribe_in(&search, window, |this, state, event, _, cx| {
            if matches!(event, InputEvent::Change) {
                let text = state.read(cx).value();
                this.list.set_search(&text);
                cx.notify();
            }
        });
        let mut shell = Self {
            env: None,
            list: ProgramList::new(Vec::new(), Date::today()),
            loading: true,
            error: None,
            search,
            icons: HashMap::new(),
            background: None,
            _subscriptions: vec![subscription],
        };
        shell.reload(cx);
        shell
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.loading = true;
        let env = self.env.clone();
        cx.spawn(async move |this, cx| {
            let loaded = cx
                .background_executor()
                .spawn(async move {
                    let env = match env {
                        Some(env) => env,
                        None => Arc::new(Environment::system().map_err(|error| error.message())?),
                    };
                    let programs = load_programs(&env);
                    Ok::<_, String>((env, programs))
                })
                .await;
            this.update(cx, |this, cx| {
                this.loading = false;
                match loaded {
                    Ok((env, programs)) => {
                        this.env = Some(env);
                        this.list.set_programs(programs, Date::today());
                        this.error = None;
                        this.load_details(cx);
                    }
                    Err(error) => this.error = Some(error.into()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Loads icons, then replaces estimated sizes with computed ones, one program at a time.
    fn load_details(&mut self, cx: &mut Context<Self>) {
        let Some(env) = self.env.clone() else { return };
        let programs = self.list.programs().to_vec();
        let sources: HashSet<IconSource> = programs
            .iter()
            .filter_map(|program| program.icon.clone())
            .filter(|source| !self.icons.contains_key(source))
            .collect();
        self.background = Some(cx.spawn(async move |this, cx| {
            let icons = cx
                .background_executor()
                .spawn(async move {
                    sources
                        .into_iter()
                        .map(|source| {
                            let image = load_icon(&source, ICON_PIXELS).and_then(render_image);
                            (source, image)
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            let updated = this.update(cx, |this, cx| {
                this.icons.extend(icons);
                cx.notify();
            });
            if updated.is_err() {
                return;
            }
            for program in programs {
                let env = env.clone();
                let size = cx
                    .background_executor()
                    .spawn(
                        async move { compute_size(&program, &env).map(|size| (program.id, size)) },
                    )
                    .await;
                let Some((id, size)) = size else { continue };
                let updated = this.update(cx, |this, cx| {
                    this.list.set_size(&id, size);
                    cx.notify();
                });
                if updated.is_err() {
                    return;
                }
            }
        }));
    }

    fn render_title_bar(&self) -> impl IntoElement {
        TitleBar::new().child(
            div()
                .flex_1()
                .flex()
                .items_center()
                .child(
                    div()
                        .w(px(220.))
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(color(theme::ACCENT))
                        .child("Phoenix Uninstaller"),
                )
                .child(
                    div().flex_1().flex().justify_center().child(
                        div().w(px(380.)).child(
                            Input::new(&self.search)
                                .small()
                                .cleanable(true)
                                .prefix(Icon::new(IconName::Search).small()),
                        ),
                    ),
                )
                .child(div().w(px(220.))),
        )
    }

    fn render_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let entity = cx.entity();
        div()
            .flex()
            .items_center()
            .gap_3()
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
    }

    fn render_list(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.loading {
            return centered_message("Carregando programas…");
        }
        if let Some(error) = &self.error {
            return centered_message(format!(
                "Não foi possível ler os programas instalados: {error}"
            ));
        }
        if self.list.visible_len() == 0 {
            return centered_message("Nenhum programa corresponde à busca e aos filtros.");
        }
        uniform_list(
            "programs",
            self.list.visible_len(),
            cx.processor(|this, range: std::ops::Range<usize>, _window, cx| {
                range
                    .map(|index| this.render_row(this.list.visible_at(index), cx))
                    .collect::<Vec<_>>()
            }),
        )
        .size_full()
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
        div().h(px(ROW_HEIGHT)).w_full().pb(px(4.)).child(
            div()
                .id(SharedString::from(format!("row-{id}")))
                .size_full()
                .flex()
                .items_center()
                .gap_4()
                .px_4()
                .rounded(px(6.))
                .bg(color(theme::ROW))
                .hover(|style| style.bg(color(theme::ROW_HOVER)))
                .on_click(toggle)
                .child(
                    Checkbox::new(SharedString::from(format!("check-{id}")))
                        .checked(selected)
                        .on_click(check),
                )
                .child(self.render_icon(program))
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
                .child(value_cell(or_dash(program.install_date, format_date))),
        )
    }

    fn render_icon(&self, program: &InstalledProgram) -> AnyElement {
        let image = program
            .icon
            .as_ref()
            .and_then(|source| self.icons.get(source))
            .cloned()
            .flatten();
        match image {
            Some(image) => img(image).size(px(24.)).flex_none().into_any_element(),
            None => div()
                .size(px(24.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .text_color(color(theme::MUTED))
                .child(Icon::new(IconName::File))
                .into_any_element(),
        }
    }

    fn render_side_panel(&self) -> impl IntoElement {
        div()
            .w(px(280.))
            .flex_none()
            .flex()
            .flex_col()
            .items_center()
            .gap_5()
            .pt_10()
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
                    .child(self.list.count_label()),
            )
            .child(self.render_recent())
            .child(div().flex_1())
            .child(
                Button::new("uninstall")
                    .primary()
                    .large()
                    .w(px(200.))
                    .label(self.list.uninstall_label())
                    .disabled(!self.list.can_uninstall()),
            )
    }

    fn render_recent(&self) -> impl IntoElement {
        div()
            .w_full()
            .p_4()
            .rounded(px(10.))
            .bg(color(theme::SURFACE))
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .text_center()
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
        .outline()
        .small()
        .rounded_full()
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
                                cx.notify();
                            });
                        }),
                )
            })
        })
}

fn render_image(icon: IconImage) -> Option<Arc<RenderImage>> {
    let buffer = image::RgbaImage::from_raw(icon.width, icon.height, icon.bgra)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}

fn value_cell(text: String) -> Div {
    div()
        .w(px(100.))
        .flex()
        .justify_end()
        .text_color(color(theme::MUTED))
        .child(text)
}

fn centered_message(text: impl Into<SharedString>) -> AnyElement {
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .text_color(color(theme::MUTED))
        .child(text.into())
        .into_any_element()
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(color(theme::BACKGROUND))
            .text_color(color(theme::FOREGROUND))
            .child(self.render_title_bar())
            .child(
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
                            .flex()
                            .items_center()
                            .gap_6()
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
                            .gap_4()
                            .p_3()
                            .rounded(px(10.))
                            .bg(color(theme::SURFACE))
                            .child(div().flex_1().min_w_0().child(self.render_list(cx)))
                            .child(self.render_side_panel()),
                    ),
            )
    }
}
