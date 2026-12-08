//! Root view: title bar, the current screen of the flow and the background work.

mod meter;
mod programs;
mod progress;
mod queue;
mod report;
mod review;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Icon, IconName, Sizable, TitleBar};
use gpui_kit::*;
use phoenix_app::flow::{Flow, ItemStatus, Screen, queue_focus};
use phoenix_app::format::format_size;
use phoenix_app::model::ProgramList;
use phoenix_core::date::Date;
use phoenix_core::env::Environment;
use phoenix_core::inventory::{
    IconImage, IconSource, InstalledProgram, compute_size, is_registered, load_icon, load_programs,
};
use phoenix_core::leftovers::{LeftoverKind, scan_leftovers};
use phoenix_core::removal::remove_leftovers;
use phoenix_core::uninstall::{FinishSignal, ProgramSnapshot, UninstallProgress, uninstall};

use crate::theme::{self, color};
use meter::ring;
use progress::ScanProgress;

/// Icons are extracted larger than drawn so they stay crisp on scaled displays.
const ICON_PIXELS: u32 = 48;

/// The search field has more vertical room than the native caption controls.
const HEADER_HEIGHT: Pixels = px(64.);
const CAPTION_HEIGHT: Pixels = px(44.);
const CONTENT_INSET: Rems = rems(2.);

/// Diameter of the progress ring.
const RING: f32 = 184.;
/// One turn of the progress ring's arc.
const RING_TURN: Duration = Duration::from_millis(1400);

pub struct Shell {
    env: Option<Arc<Environment>>,
    list: ProgramList,
    program_scroll: UniformListScrollHandle,
    flow: Flow,
    loading: bool,
    error: Option<SharedString>,
    search: Entity<InputState>,
    icons: HashMap<IconSource, Option<Arc<RenderImage>>>,
    fallback_icon: Option<Arc<RenderImage>>,
    /// "Já terminei" for the uninstaller currently running.
    finish: FinishSignal,
    external_percent: Option<u8>,
    scan_progress: ScanProgress,
    /// Inventory loading for the current refresh; dropping it cancels the task.
    inventory_load: Option<Task<()>>,
    /// Collapsed nodes of the leftover tree: a program group alone, or one of its sections.
    collapsed: HashSet<(usize, Option<LeftoverKind>)>,
    collapsed_folders: HashSet<usize>,
    folder_pages: HashMap<usize, usize>,
    /// Whether the report lists every removed item.
    show_details: bool,
    /// The ring's arc turns from here, in fractions of a turn (`spin_turn`).
    spin_epoch: Instant,
    spin_turn: f32,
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
                this.program_scroll
                    .scroll_to_item_strict(0, ScrollStrategy::Top);
                cx.notify();
            }
        });
        let mut shell = Self {
            env: None,
            list: ProgramList::new(Vec::new(), Date::today()),
            program_scroll: UniformListScrollHandle::new(),
            flow: Flow::new(),
            loading: true,
            error: None,
            search,
            icons: HashMap::new(),
            fallback_icon: None,
            finish: FinishSignal::new(),
            external_percent: None,
            scan_progress: ScanProgress::START,
            inventory_load: None,
            collapsed: HashSet::new(),
            collapsed_folders: HashSet::new(),
            folder_pages: HashMap::new(),
            show_details: false,
            spin_epoch: Instant::now(),
            spin_turn: 0.,
            _subscriptions: vec![subscription],
        };
        shell.reload(cx);
        shell
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.loading = true;
        self.program_scroll
            .scroll_to_item_strict(0, ScrollStrategy::Top);
        let env = self.env.clone();
        self.inventory_load = Some(cx.spawn(async move |this, cx| {
            let loaded = cx
                .background_executor()
                .spawn(async move {
                    let (env, fallback_icon) = match env {
                        Some(env) => (env, None),
                        None => {
                            let env = Environment::system().map_err(|error| error.message())?;
                            let source = IconSource {
                                path: env.folders.system_dir().join("msiexec.exe"),
                                index: 0,
                            };
                            let fallback_icon =
                                load_icon(&source, ICON_PIXELS).and_then(render_image);
                            (Arc::new(env), fallback_icon)
                        }
                    };
                    let mut programs = load_programs(&env);
                    // Resolve sizes before publishing so the default size order is stable.
                    for program in &mut programs {
                        if let Some(size) = compute_size(program, &env) {
                            program.size = Some(size);
                        }
                    }
                    Ok::<_, String>((env, programs, fallback_icon))
                })
                .await;
            let (env, programs, fallback_icon) = match loaded {
                Ok(loaded) => loaded,
                Err(error) => {
                    this.update(cx, |this, cx| {
                        this.loading = false;
                        this.error = Some(error.into());
                        cx.notify();
                    })
                    .ok();
                    return;
                }
            };
            let Ok(sources) = this.update(cx, |this, _| {
                programs
                    .iter()
                    .filter_map(|program| program.icon.as_ref())
                    .filter(|source| !this.icons.contains_key(*source))
                    .collect::<HashSet<_>>()
                    .into_iter()
                    .cloned()
                    .collect::<Vec<_>>()
            }) else {
                return;
            };
            let icons = if sources.is_empty() {
                Vec::new()
            } else {
                cx.background_executor()
                    .spawn(async move {
                        sources
                            .into_iter()
                            .map(|source| {
                                let image = load_icon(&source, ICON_PIXELS).and_then(render_image);
                                (source, image)
                            })
                            .collect::<Vec<_>>()
                    })
                    .await
            };
            this.update(cx, |this, cx| {
                if this.env.is_none() {
                    this.fallback_icon = fallback_icon;
                }
                this.env = Some(env);
                this.icons.extend(icons);
                this.list.set_programs(programs, Date::today());
                this.error = None;
                this.loading = false;
                cx.notify();
            })
            .ok();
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
        self.collapsed.clear();
        self.collapsed_folders.clear();
        self.folder_pages.clear();
        self.show_details = false;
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
        self.external_percent = None;
        let progress = UninstallProgress::default();
        let observed = progress.clone();
        // Only redraw when the provider's reading changes. An unknown value
        // still drives the indeterminate animation from the render loop.
        let observe = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(200))
                    .await;
                let value = observed.percent();
                if this
                    .update(cx, |this, cx| {
                        if this.external_percent != value {
                            this.external_percent = value;
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        // Detached: an uninstaller must never be cancelled by the app.
        cx.spawn(async move |this, cx| {
            let (snapshot, outcome) = cx
                .background_executor()
                .spawn(async move {
                    let snapshot = ProgramSnapshot::of(&program, &env);
                    let outcome = uninstall(&program, &env, &finish, &progress);
                    (snapshot, outcome)
                })
                .await;
            drop(observe);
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
        self.scan_progress = ScanProgress::START;
        let (sender, receiver) = async_channel::unbounded();
        cx.spawn(async move |this, cx| {
            let worker = cx.background_executor().spawn(async move {
                let installed = load_programs(&env);
                let mut seen = HashSet::new();
                let total = targets.len();
                targets
                    .iter()
                    .enumerate()
                    .flat_map(|(index, snapshot)| {
                        scan_leftovers(snapshot, &installed, &env, |phase| {
                            let _ = sender.try_send(ScanProgress::entering(index, total, phase));
                        })
                    })
                    .filter(|leftover| seen.insert(leftover.location.clone()))
                    .collect::<Vec<_>>()
            });
            while let Ok(progress) = receiver.recv().await {
                if this
                    .update(cx, |this, cx| {
                        this.scan_progress = progress;
                        cx.notify();
                    })
                    .is_err()
                {
                    return;
                }
            }
            let leftovers = worker.await;
            if this
                .update(cx, |this, cx| {
                    this.scan_progress = ScanProgress::READY;
                    cx.notify();
                })
                .is_err()
            {
                return;
            }
            // Give the completed ring a paint before replacing it with the results.
            cx.background_executor()
                .timer(Duration::from_millis(220))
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

    /// Whether a dialog with a running ring is open.
    fn spinning(&self) -> bool {
        match self.flow.screen() {
            Screen::Queue(items) => queue_focus(items).is_some_and(|index| {
                self.external_percent.is_none()
                    && matches!(
                        items[index].status,
                        ItemStatus::Running | ItemStatus::Waiting
                    )
            }),
            Screen::Review(_) => false,
            Screen::Removing(_) => true,
            Screen::Programs
            | Screen::ConfirmUninstall(_)
            | Screen::ConfirmRemoval(_)
            | Screen::Report(_) => false,
        }
    }

    fn render_title_bar(&self) -> impl IntoElement {
        div()
            .relative()
            .flex_none()
            .h(HEADER_HEIGHT)
            .child(
                TitleBar::new()
                    .h(CAPTION_HEIGHT)
                    .pl_0()
                    .cursor_pointer()
                    // Keep the arrow on the drag region, not the pointing hand.
                    .child(div().size_full().cursor_default()),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .mt(px(10.))
                    .px(CONTENT_INSET)
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(17.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(color(theme::ACCENT))
                            .child("Phoenix Uninstaller"),
                    )
                    .children(matches!(self.flow.screen(), Screen::Programs).then(|| {
                        let input = Input::new(&self.search)
                            .large()
                            .py(px(8.))
                            .focus_bordered(false)
                            .cleanable(true)
                            .prefix(Icon::new(IconName::Search));
                        div()
                            .id("title-search")
                            .occlude()
                            .w(px(420.))
                            .flex_none()
                            .child(Styled::h(input, rems(2.75 * 0.9)))
                    }))
                    // Equal side columns keep the search centered in the window.
                    .child(div().flex_1()),
            )
    }

    fn render_icon(&self, program: &InstalledProgram, size: f32) -> AnyElement {
        let image = program
            .icon
            .as_ref()
            .and_then(|source| self.icons.get(source))
            .and_then(Option::as_ref)
            .or(self.fallback_icon.as_ref());
        match image {
            Some(image) => img(image.clone())
                .size(px(size))
                .flex_none()
                .into_any_element(),
            None => div()
                .size(px(size))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .text_color(color(theme::MUTED))
                .child(Icon::new(IconName::File).size(px(size * 0.7)))
                .into_any_element(),
        }
    }

    /// Icon, name and size of a program, stacked; the center of the dialogs.
    /// Inside the ring the name gets two short lines; elsewhere one long line.
    fn render_badge(&self, program: &InstalledProgram, in_ring: bool) -> Div {
        let name = div()
            .mt_1()
            .w_full()
            .text_center()
            .font_weight(FontWeight::SEMIBOLD)
            .child(program.name.clone());
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap_1()
            .max_w(px(if in_ring { RING - 40. } else { 480. }))
            .child(self.render_icon(program, if in_ring { 40. } else { 48. }))
            .child(if in_ring {
                name.text_sm().line_clamp(2)
            } else {
                name.truncate()
            })
            .children(program.size.map(|size| {
                div()
                    .text_sm()
                    .text_color(color(theme::MUTED))
                    .child(format_size(size.bytes))
            }))
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The ring is the only sign that a long uninstaller is still being
        // watched, so it keeps turning even when Windows animations are off
        // (GPUI's `with_animation` freezes then).
        if self.spinning() {
            let elapsed = self.spin_epoch.elapsed().as_secs_f32();
            self.spin_turn = elapsed / RING_TURN.as_secs_f32() % 1.;
            window.request_animation_frame();
        }
        let dialog = match self.flow.screen() {
            Screen::Programs => None,
            Screen::ConfirmUninstall(programs) => Some(self.render_confirm_uninstall(programs, cx)),
            Screen::Queue(items) => Some(self.render_queue(items, cx)),
            Screen::Review(review) => Some(self.render_review(review, cx)),
            Screen::ConfirmRemoval(review) => Some(self.render_confirm_removal(review, cx)),
            Screen::Removing(review) => Some(self.render_removing(review)),
            Screen::Report(report) => Some(self.render_report(report, cx)),
        };
        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(color(theme::BACKGROUND))
            .text_color(color(theme::FOREGROUND))
            .child(self.render_title_bar())
            .child(
                // The flow opens dialogs over the programs, below the title bar,
                // so the window can still be moved and minimized meanwhile.
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(self.render_programs(window, cx))
                    .children(dialog.map(modal)),
            )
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

/// A dimmed layer with a centered dialog; blocks clicks below it.
fn modal(dialog: Div) -> AnyElement {
    div()
        .id("modal")
        .absolute()
        .inset_0()
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .bg(gpui_kit::hsla(0., 0., 0., 0.65))
        .child(dialog)
        .into_any_element()
}

/// Every step of the flow uses the same dialog frame, so moving from one step
/// to the next only changes its content.
pub(super) fn dialog() -> Div {
    div()
        .w(px(840.))
        .h(px(560.))
        .px_10()
        .py_8()
        .rounded(px(14.))
        .bg(color(theme::DIALOG))
        .border_1()
        .border_color(color(theme::BORDER))
        .shadow_lg()
        .flex()
        .flex_col()
        .items_center()
        .gap_5()
}

/// The dialog's title line.
pub(super) fn headline(text: impl Into<SharedString>) -> Div {
    div()
        .text_lg()
        .text_center()
        .font_weight(FontWeight::MEDIUM)
        .child(text.into())
}

/// A muted line below a headline.
pub(super) fn hint(text: impl Into<SharedString>) -> Div {
    div()
        .max_w(px(560.))
        .text_sm()
        .text_center()
        .text_color(color(theme::MUTED))
        .child(text.into())
}

/// Centered row of pill buttons at the bottom of a dialog.
pub(super) fn buttons(children: impl IntoIterator<Item = Button>) -> Div {
    div()
        .flex()
        .justify_center()
        .gap_5()
        .pt_2()
        .children(children)
}

fn action_cursor(enabled: bool) -> CursorStyle {
    if enabled {
        CursorStyle::PointingHand
    } else {
        CursorStyle::Arrow
    }
}

/// A pill button; `primary` is the step's main action.
pub(super) fn pill(id: impl Into<ElementId>, label: &str, primary: bool) -> Button {
    let button = Button::new(id)
        .cursor_pointer()
        .large()
        .rounded_full()
        .min_w(px(180.))
        .px_8()
        .label(label.to_owned());
    if primary {
        button.primary()
    } else {
        button.secondary()
    }
}

/// A small circled icon that opens a final or decision dialog.
pub(super) fn mark(icon: impl Into<Icon>, tone: u32) -> Div {
    div()
        .flex_none()
        .size(px(76.))
        .rounded_full()
        .border_2()
        .border_color(color(tone))
        .flex()
        .items_center()
        .justify_center()
        .text_color(color(tone))
        .child(icon.into().size(px(34.)))
}
