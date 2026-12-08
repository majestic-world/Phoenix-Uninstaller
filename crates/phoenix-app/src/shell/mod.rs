//! Root view: title bar, the current screen of the flow and the background work.

mod programs;
mod queue;
mod report;
mod review;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Icon, IconName, Sizable, TitleBar};
use gpui_kit::*;
use phoenix_app::flow::{Flow, Screen};
use phoenix_app::model::ProgramList;
use phoenix_core::date::Date;
use phoenix_core::env::Environment;
use phoenix_core::inventory::{
    IconImage, IconSource, InstalledProgram, compute_size, is_registered, load_icon, load_programs,
};
use phoenix_core::leftovers::scan_leftovers;
use phoenix_core::removal::remove_leftovers;
use phoenix_core::uninstall::{FinishSignal, ProgramSnapshot, uninstall};

use crate::theme::{self, color};

/// Icons are extracted larger than drawn so they stay crisp on scaled displays.
const ICON_PIXELS: u32 = 48;

pub struct Shell {
    env: Option<Arc<Environment>>,
    list: ProgramList,
    flow: Flow,
    loading: bool,
    error: Option<SharedString>,
    search: Entity<InputState>,
    icons: HashMap<IconSource, Option<Arc<RenderImage>>>,
    /// "Já terminei" for the uninstaller currently running.
    finish: FinishSignal,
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
            flow: Flow::new(),
            loading: true,
            error: None,
            search,
            icons: HashMap::new(),
            finish: FinishSignal::new(),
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

    fn request_uninstall(&mut self, programs: Vec<InstalledProgram>, cx: &mut Context<Self>) {
        self.flow.request_uninstall(programs);
        cx.notify();
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        self.flow.cancel();
        cx.notify();
    }

    fn confirm_uninstall(&mut self, cx: &mut Context<Self>) {
        self.flow.confirm_uninstall();
        self.list.clear_selection();
        self.run_next(cx);
        cx.notify();
    }

    /// Starts the next uninstaller of the queue, if none is running.
    fn run_next(&mut self, cx: &mut Context<Self>) {
        let Some(env) = self.env.clone() else { return };
        let Some((index, program)) = self.flow.start_next() else {
            return;
        };
        let finish = self.finish.clone();
        finish.reset();
        // Detached: an uninstaller must never be cancelled by the app.
        cx.spawn(async move |this, cx| {
            let (snapshot, outcome) = cx
                .background_executor()
                .spawn(async move {
                    let snapshot = ProgramSnapshot::of(&program, &env);
                    let outcome = uninstall(&program, &env, &finish);
                    (snapshot, outcome)
                })
                .await;
            this.update(cx, |this, cx| {
                this.flow.record(index, snapshot, outcome);
                this.run_next(cx);
                this.scan_if_ready(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Starts the leftover scan as soon as the queue is settled.
    fn scan_if_ready(&mut self, cx: &mut Context<Self>) {
        let Some(env) = self.env.clone() else { return };
        let Some(targets) = self.flow.begin_scan() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let leftovers = cx
                .background_executor()
                .spawn(async move {
                    let installed = load_programs(&env);
                    let mut seen = HashSet::new();
                    targets
                        .iter()
                        .flat_map(|snapshot| scan_leftovers(snapshot, &installed, &env))
                        .filter(|leftover| seen.insert(leftover.location.clone()))
                        .collect::<Vec<_>>()
                })
                .await;
            this.update(cx, |this, cx| {
                this.flow.scan_finished(leftovers);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn request_removal(&mut self, cx: &mut Context<Self>) {
        self.flow.request_removal();
        cx.notify();
    }

    fn confirm_removal(&mut self, cx: &mut Context<Self>) {
        let Some(env) = self.env.clone() else { return };
        let selected = self.flow.confirm_removal();
        if selected.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            let report = cx
                .background_executor()
                .spawn(async move { remove_leftovers(&selected, &load_programs(&env), &env) })
                .await;
            this.update(cx, |this, cx| {
                this.flow.removal_finished(report);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn finish_current(&mut self) {
        self.finish.finish();
    }

    fn recheck(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Screen::Queue(items) = self.flow.screen() {
            let still_registered = is_registered(&items[index].program.registry_key);
            self.flow.recheck(index, still_registered);
            self.scan_if_ready(cx);
            cx.notify();
        }
    }

    fn ignore(&mut self, index: usize, cx: &mut Context<Self>) {
        self.flow.ignore(index);
        self.scan_if_ready(cx);
        cx.notify();
    }

    fn scan_orphan(&mut self, index: usize, cx: &mut Context<Self>) {
        self.flow.scan_orphan(index);
        self.scan_if_ready(cx);
        cx.notify();
    }

    fn finish_flow(&mut self, cx: &mut Context<Self>) {
        self.flow.finish();
        self.reload(cx);
        cx.notify();
    }

    /// The search box only shows on the programs screen, where it applies.
    fn render_title_bar(&self) -> impl IntoElement {
        let searchable = matches!(
            self.flow.screen(),
            Screen::Programs | Screen::ConfirmUninstall(_)
        );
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
                    div()
                        .flex_1()
                        .flex()
                        .justify_center()
                        .children(searchable.then(|| {
                            div().w(px(380.)).child(
                                Input::new(&self.search)
                                    .small()
                                    .cleanable(true)
                                    .prefix(Icon::new(IconName::Search).small()),
                            )
                        })),
                )
                .child(div().w(px(220.))),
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
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match self.flow.screen() {
            Screen::Programs | Screen::ConfirmUninstall(_) => {
                self.render_programs(cx).into_any_element()
            }
            Screen::Queue(_) => self.render_queue(cx).into_any_element(),
            Screen::Review(review) | Screen::ConfirmRemoval(review) => {
                self.render_review(review, false, cx).into_any_element()
            }
            Screen::Removing(review) => self.render_review(review, true, cx).into_any_element(),
            Screen::Report(report) => self.render_report(report, cx).into_any_element(),
        };
        let overlay = match self.flow.screen() {
            Screen::ConfirmUninstall(programs) => Some(self.render_confirm_uninstall(programs, cx)),
            Screen::ConfirmRemoval(review) => Some(self.render_confirm_removal(review, cx)),
            Screen::Programs
            | Screen::Queue(_)
            | Screen::Review(_)
            | Screen::Removing(_)
            | Screen::Report(_) => None,
        };
        div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(color(theme::BACKGROUND))
            .text_color(color(theme::FOREGROUND))
            .child(self.render_title_bar())
            .child(content)
            .children(overlay)
    }
}

fn render_image(icon: IconImage) -> Option<Arc<RenderImage>> {
    let buffer = image::RgbaImage::from_raw(icon.width, icon.height, icon.bgra)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}

pub(super) fn centered_message(text: impl Into<SharedString>) -> AnyElement {
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .text_color(color(theme::MUTED))
        .child(text.into())
        .into_any_element()
}

/// A dimmed layer over the window with a centered card; blocks clicks below it.
pub(super) fn modal(card: impl IntoElement) -> AnyElement {
    div()
        .id("modal")
        .absolute()
        .inset_0()
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .bg(gpui_kit::hsla(0., 0., 0., 0.6))
        .child(card)
        .into_any_element()
}

/// A dialog card.
pub(super) fn card() -> Div {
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
