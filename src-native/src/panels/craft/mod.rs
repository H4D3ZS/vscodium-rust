//! Craft panel: Study / Build / Check / Ready for rebuilding a website as your own version.
//!
//! All logic lives in `engine::domain::craft` (testable without a window); this draws its
//! [`Status`] and starts its jobs on the engine's detached runtime. Builds go to
//! `<workspace>/craft-out/<site>/`, and the builder's permission prompts are the ACP ones.

mod results;
mod widgets;

use crate::app_state::HadesNativeState;
use crate::state::TextFieldCapture;
use crate::ui::icons::IconName;
use crate::HadesAppView;
use ::engine::domain::craft::{self, AgentChoice, Craft, Status, Target, NOTICE};
use gpui_kit::gpui::*;
use widgets::{button, chip, field, section};

/// What the user typed and picked (everything else is the engine's [`Status`]).
#[derive(Clone)]
pub struct CraftUi {
    pub url: String,
    pub goal: String,
    /// "I have the right to study and rebuild this", required before Study.
    pub acknowledged: bool,
    pub agent: AgentChoice,
    pub agents: Vec<AgentChoice>,
}

impl Default for CraftUi {
    fn default() -> Self {
        let agents = ::engine::domain::acp::registry::presets()
            .into_iter()
            .map(|a| AgentChoice::Acp(a.id));
        Self {
            url: String::new(),
            goal: String::new(),
            acknowledged: false,
            agent: AgentChoice::Builtin,
            agents: std::iter::once(AgentChoice::Builtin)
                .chain(agents)
                .collect(),
        }
    }
}

fn run(fut: impl std::future::Future<Output = ()> + Send + 'static) {
    ::engine::event_sink::spawn_detached(fut);
}

fn study(craft: Craft, url: String) {
    run(async move {
        let _ = craft.study(Target::Website(url)).await;
    });
}

fn build(craft: Craft, goal: String, agent: AgentChoice) {
    run(async move {
        let Some(plan) = craft.plan() else { return };
        match craft
            .start_build(::engine::domain::craft::Plan { goal, ..plan }, agent)
            .await
        {
            Ok(job) => {
                let _ = job.wait().await;
            }
            Err(_) => {} // the reason is already in the status line
        }
    });
}

fn check(craft: Craft) {
    run(async move {
        let _ = craft.check_latest().await;
    });
}

fn inputs(
    state: &HadesNativeState,
    ui: &CraftUi,
    busy: bool,
    cx: &mut Context<HadesAppView>,
) -> Div {
    let theme = &state.theme;
    let cap = state.text_capture;
    let ack = ui.acknowledged;
    let ack_row = div()
        .flex()
        .flex_row()
        .items_center()
        .gap_1p5()
        .cursor_pointer()
        .text_xs()
        .text_color(theme.text_muted)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _e, _w, cx| {
                this.state.craft.acknowledged = !this.state.craft.acknowledged;
                cx.notify();
            }),
        )
        .child(
            div()
                .size(px(12.0))
                .rounded(px(2.0))
                .border_1()
                .border_color(theme.border_focus)
                .bg(if ack { theme.accent } else { theme.bg_input }),
        )
        .child("I have the right to study and rebuild this target");
    let mut chips = div().flex().flex_row().flex_wrap().gap_1();
    for choice in ui.agents.clone() {
        let c = choice.clone();
        chips = chips.child(
            chip(theme, &choice.label(), choice == ui.agent).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _e, _w, cx| {
                    this.state.craft.agent = c.clone();
                    cx.notify();
                }),
            ),
        );
    }
    let can_study = ack && !busy && !ui.url.trim().is_empty();
    section(theme, "TARGET")
        .child(
            div()
                .text_xs()
                .text_color(theme.status_yellow)
                .child(NOTICE),
        )
        .child(field(
            theme,
            cap == TextFieldCapture::CraftUrl,
            &ui.url,
            "https://example.com",
            TextFieldCapture::CraftUrl,
            cx,
        ))
        .child(field(
            theme,
            cap == TextFieldCapture::CraftGoal,
            &ui.goal,
            "What should your version be? (optional)",
            TextFieldCapture::CraftGoal,
            cx,
        ))
        .child(ack_row)
        .child(
            div()
                .text_xs()
                .text_color(theme.text_subtle)
                .child("Builder agent"),
        )
        .child(chips)
        .child(div().flex().flex_row().gap_1p5().child(
            button(theme, "Study", IconName::Globe, can_study, true).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _e, _w, cx| {
                    let (ui, root) = (&this.state.craft, this.state.workspace.root.clone());
                    if !ui.acknowledged || ui.url.trim().is_empty() {
                        this.state.toast_manager.push_warning(
                            "Enter an address and confirm you have the right to study it",
                        );
                    } else {
                        study(craft::shared(&root), ui.url.trim().to_string());
                    }
                    cx.notify();
                }),
            ),
        ))
}

fn actions(state: &HadesNativeState, status: &Status, cx: &mut Context<HadesAppView>) -> Div {
    let theme = &state.theme;
    let studied = status.study.is_some();
    let b = button(
        theme,
        "Build",
        IconName::Send,
        studied && !status.running,
        true,
    )
    .on_mouse_down(
        MouseButton::Left,
        cx.listener(|this, _e, _w, cx| {
            let (ui, root) = (&this.state.craft, this.state.workspace.root.clone());
            build(craft::shared(&root), ui.goal.clone(), ui.agent.clone());
            cx.notify();
        }),
    );
    let c = button(
        theme,
        "Check",
        IconName::Check,
        studied && !status.running,
        false,
    )
    .on_mouse_down(
        MouseButton::Left,
        cx.listener(|this, _e, _w, cx| {
            check(craft::shared(&this.state.workspace.root));
            cx.notify();
        }),
    );
    let stop = button(theme, "Stop", IconName::Square, status.running, false).on_mouse_down(
        MouseButton::Left,
        cx.listener(|this, _e, _w, cx| {
            let craft = craft::shared(&this.state.workspace.root);
            run(async move { craft.cancel().await });
            cx.notify();
        }),
    );
    section(theme, "BUILD").child(
        div()
            .flex()
            .flex_row()
            .gap_1p5()
            .child(b)
            .child(c)
            .child(stop),
    )
}

pub fn render_craft_panel(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;
    let craft = craft::shared(&state.workspace.root);
    let status = craft.status();
    let mut body = div()
        .id("craft_panel_scroll")
        .flex()
        .flex_col()
        .size_full()
        .p_3()
        .gap_2()
        .overflow_y_scroll()
        .bg(theme.bg_sidebar)
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(theme.text_primary)
                .child("CRAFT"),
        )
        .child(results::steps(theme, &status))
        .child(inputs(state, &state.craft, status.running, cx))
        .child(actions(state, &status, cx))
        .child(results::progress(theme, &status));
    if let Some(p) = results::permissions(theme, &status, &craft, cx) {
        body = body.child(p);
    }
    if let Some(c) = results::comparison(theme, &status) {
        body = body.child(c);
    }
    if let Some(b) = status
        .build
        .as_ref()
        .filter(|_| status.step == craft::Step::Ready)
    {
        body = body.child(
            section(theme, "READY").child(
                div()
                    .text_xs()
                    .text_color(theme.status_green)
                    .child(format!("Your version is in {}", b.site_dir.display())),
            ),
        );
    }
    body
}
