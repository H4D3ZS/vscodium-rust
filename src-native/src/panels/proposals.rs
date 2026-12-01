//! Pending model edits, with review before they touch the tree.
//!
//! Ported from upstream's proposal cards. The engine already queues every
//! proposed write in `Sentient::pending_proposals` (and emits `propose-edit`);
//! the native shell read neither, so an agent edit either landed silently or
//! was lost. This is the review surface: what changed, in which file, diff it,
//! then apply or reject.
//!
//! Applying writes the file and reloads any open tab for it, so the editor can
//! never keep a stale buffer over changed bytes on disk.

use crate::app_state::HadesNativeState;
use crate::ui::icons::{icon_12, IconName};
use crate::HadesAppView;
use gpui_kit::gpui::*;

// `EditProposal` lives in the engine crate; this panel only draws it.
pub use ::engine::domain::shell::proposals::*;

pub fn render_proposals_panel(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;

    div()
        .flex()
        .flex_col()
        .size_full()
        .p_2()
        .gap_1p5()
        .overflow_hidden()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.text_primary)
                        .child(format!("PENDING EDITS ({})", state.chat.proposals.len())),
                )
                .children((!state.chat.proposals.is_empty()).then(|| {
                    div()
                        .flex()
                        .flex_row()
                        .gap_1p5()
                        .child(
                            div()
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.0))
                                .bg(theme.accent)
                                .cursor_pointer()
                                .hover(|s| s.opacity(0.85))
                                .text_xs()
                                .text_color(theme.text_on_accent)
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _e, _w, cx| {
                                        this.state.apply_all_proposals();
                                        cx.notify();
                                    }),
                                )
                                .child("Apply all"),
                        )
                        .child(
                            div()
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.0))
                                .bg(theme.bg_raised)
                                .border_1()
                                .border_color(theme.border_subtle)
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.bg_hover))
                                .text_xs()
                                .text_color(theme.text_primary)
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _e, _w, cx| {
                                        let n = this.state.chat.proposals.len();
                                        this.state.chat.proposals.clear();
                                        this.state
                                            .toast_manager
                                            .push_info(&format!("Rejected {n} pending edit(s)"));
                                        cx.notify();
                                    }),
                                )
                                .child("Reject all"),
                        )
                })),
        )
        .child(
            div()
                .id("proposals_scroll")
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.0))
                .gap_1()
                .overflow_y_scroll()
                .children(state.chat.proposals.iter().enumerate().map(|(idx, p)| {
                    let (added, removed) = p.line_delta();
                    let path = p.path.clone();
                    let short = path
                        .rsplit(['/', '\\'])
                        .next()
                        .unwrap_or(&path)
                        .to_string();
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .p_2()
                        .rounded(px(5.0))
                        .bg(theme.bg_raised)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_1p5()
                                .child(icon_12(IconName::FileCode, theme.text_subtle))
                                .child(
                                    div()
                                        .flex_1()
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme.text_primary)
                                        .child(short),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.status_green)
                                        .child(format!("+{added}")),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.status_red)
                                        .child(format!("-{removed}")),
                                ),
                        )
                        .child(div().text_xs().text_color(theme.text_subtle).child(p.path.clone()))
                        .children((!p.description.is_empty()).then(|| {
                            div()
                                .text_xs()
                                .text_color(theme.text_muted)
                                .child(p.description.chars().take(300).collect::<String>())
                        }))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .gap_1p5()
                                .child(
                                    div()
                                        .px_2()
                                        .py_0p5()
                                        .rounded(px(4.0))
                                        .bg(theme.bg_card)
                                        .border_1()
                                        .border_color(theme.border_subtle)
                                        .cursor_pointer()
                                        .hover(|s| s.bg(theme.bg_hover))
                                        .text_xs()
                                        .text_color(theme.text_primary)
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _e, _w, cx| {
                                                this.open_proposal_diff(idx);
                                                cx.notify();
                                            }),
                                        )
                                        .child("Diff"),
                                )
                                .child(
                                    div()
                                        .px_2()
                                        .py_0p5()
                                        .rounded(px(4.0))
                                        .bg(rgba(0x22c55e33))
                                        .cursor_pointer()
                                        .hover(|s| s.opacity(0.85))
                                        .text_xs()
                                        .text_color(theme.status_green)
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _e, _w, cx| {
                                                this.state.apply_proposal(idx);
                                                cx.notify();
                                            }),
                                        )
                                        .child("Apply"),
                                )
                                .child(
                                    div()
                                        .px_2()
                                        .py_0p5()
                                        .rounded(px(4.0))
                                        .bg(theme.bg_card)
                                        .border_1()
                                        .border_color(theme.border_subtle)
                                        .cursor_pointer()
                                        .hover(|s| s.bg(theme.bg_hover))
                                        .text_xs()
                                        .text_color(theme.text_muted)
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _e, _w, cx| {
                                                if idx < this.state.chat.proposals.len() {
                                                    this.state.chat.proposals.remove(idx);
                                                }
                                                cx.notify();
                                            }),
                                        )
                                        .child("Reject"),
                                ),
                        )
                }))
                .children(state.chat.proposals.is_empty().then(|| {
                    div()
                        .p_2()
                        .text_xs()
                        .text_color(theme.text_subtle)
                        .child("No pending edits. Agent writes that need review show up here.")
                })),
        )
}

pub struct ProposalsPanel;

impl crate::panels::traits::BottomPanelTab for ProposalsPanel {
    fn id(&self) -> &'static str {
        "proposals"
    }

    fn title(&self) -> &'static str {
        "PENDING EDITS"
    }

    fn badge(&self, state: &HadesNativeState) -> Option<String> {
        // The count is the point: an edit waiting unseen is the failure mode.
        (!state.chat.proposals.is_empty()).then(|| state.chat.proposals.len().to_string())
    }

    fn render(&self, state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> AnyElement {
        render_proposals_panel(state, cx).into_any_element()
    }
}
