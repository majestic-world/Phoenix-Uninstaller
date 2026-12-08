//! Root view: title bar and the programs screen.

use std::sync::Arc;

use gpui_kit::component::TitleBar;
use gpui_kit::*;
use phoenix_app::format::{format_date, format_size, or_dash};
use phoenix_core::env::Environment;
use phoenix_core::inventory::{InstalledProgram, load_programs};

use crate::theme::{self, color};

const ROW_HEIGHT: f32 = 50.;

pub struct Shell {
    env: Option<Arc<Environment>>,
    programs: Vec<InstalledProgram>,
    loading: bool,
    error: Option<SharedString>,
}

impl Shell {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let mut shell = Self {
            env: None,
            programs: Vec::new(),
            loading: true,
            error: None,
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
                    Ok((env, mut programs)) => {
                        programs.sort_by_cached_key(|p| p.name.to_lowercase());
                        this.env = Some(env);
                        this.programs = programs;
                        this.error = None;
                    }
                    Err(error) => this.error = Some(error.into()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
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
        uniform_list(
            "programs",
            self.programs.len(),
            cx.processor(|this, range: std::ops::Range<usize>, _window, _cx| {
                range
                    .map(|index| program_row(&this.programs[index]))
                    .collect::<Vec<_>>()
            }),
        )
        .size_full()
        .into_any_element()
    }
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

fn program_row(program: &InstalledProgram) -> Div {
    div().h(px(ROW_HEIGHT)).w_full().pb(px(4.)).child(
        div()
            .size_full()
            .flex()
            .items_center()
            .gap_4()
            .px_4()
            .rounded(px(6.))
            .bg(color(theme::ROW))
            .hover(|style| style.bg(color(theme::ROW_HOVER)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(program.name.clone()),
            )
            .child(
                div()
                    .w(px(100.))
                    .flex()
                    .justify_end()
                    .text_color(color(theme::MUTED))
                    .child(or_dash(program.size.map(|size| size.bytes), format_size)),
            )
            .child(
                div()
                    .w(px(100.))
                    .flex()
                    .justify_end()
                    .text_color(color(theme::MUTED))
                    .child(or_dash(program.install_date, format_date)),
            ),
    )
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(color(theme::BACKGROUND))
            .text_color(color(theme::FOREGROUND))
            .child(
                TitleBar::new().child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(color(theme::ACCENT))
                        .child("Phoenix Uninstaller"),
                ),
            )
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
                            .text_2xl()
                            .font_weight(FontWeight::BOLD)
                            .child("Programas"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .p_3()
                            .rounded(px(10.))
                            .bg(color(theme::SURFACE))
                            .child(self.render_list(cx)),
                    ),
            )
    }
}
