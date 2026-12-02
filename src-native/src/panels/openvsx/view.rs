//! Rendering for the "VS Code (Open VSX)" section.

use super::{actions, panel, Row};
use crate::app_state::HadesNativeState;
use crate::theme::Theme;
use crate::HadesAppView;
use ::engine::domain::shell::editor_engine::lsp::ext_servers;
use gpui_kit::gpui::*;

fn button(label: &str, color: Rgba, theme: &Theme) -> Div {
    div()
        .px_2()
        .py_0p5()
        .rounded(px(3.0))
        .border_1()
        .border_color(color)
        .text_xs()
        .text_color(color)
        .bg(theme.bg_card)
        .cursor_pointer()
        .hover(|s| s.opacity(0.8))
        .child(label.to_string())
}

pub fn render(state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> impl IntoElement {
    let theme = &state.theme;
    let p = panel();
    let query = state.vsx.search_query.trim().to_string();
    let mut root = div().flex().flex_col().gap_2().mt_2().p_2().rounded(px(4.0)).bg(theme.bg_raised).child(
        div().flex().flex_col().gap_0p5()
            .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(theme.accent).child("VS CODE (OPEN VSX)"))
            .child(div().text_xs().text_color(theme.text_subtle).child(
                "Language servers only: no extension JS runs, and nothing starts until you approve its command.",
            )),
    );

    root = root.child(
        button("Search Open VSX with the query above", theme.accent, theme).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |_this, _e, window, cx| {
                if query.is_empty() {
                    panel().message =
                        "Type a search above first, or pick a known language server below.".into();
                    cx.notify();
                } else {
                    actions::search(window, cx, query.clone());
                }
            }),
        ),
    );
    if !p.busy.is_empty() || !p.message.is_empty() {
        let text = if p.busy.is_empty() {
            p.message.clone()
        } else {
            p.busy.clone()
        };
        root = root.child(div().text_xs().text_color(theme.status_yellow).child(text));
    }

    // Search hits first, then the known-server table as quick picks.
    let mut ids: Vec<String> = p.results.iter().map(|r| r.id().to_lowercase()).collect();
    for known in ext_servers::registry(&ext_servers::cache_dir()).ids() {
        if !ids.iter().any(|i| i == known) {
            ids.push(known.to_string());
        }
    }
    let installed: Vec<String> = p.rows.iter().map(|r| r.id.clone()).collect();
    root = root.child(
        div()
            .text_xs()
            .text_color(theme.text_muted)
            .child("AVAILABLE"),
    );
    for id in ids.into_iter().filter(|i| !installed.contains(i)).take(16) {
        let label = p
            .results
            .iter()
            .find(|r| r.id().eq_ignore_ascii_case(&id))
            .map_or(String::new(), |r| {
                let mut label = format!(
                    "{} - {}",
                    r.version,
                    r.display_name.as_deref().unwrap_or_default()
                );
                if let Some(rating) = r.average_rating.filter(|rating| *rating > 0.0) {
                    let score = crate::panels::extensions::format_rating(rating);
                    label.push_str(&format!(" · ★ {score}"));
                }
                label
            });
        root = root.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .text_xs()
                        .text_color(theme.text_primary)
                        .child(format!("{id} {label}")),
                )
                .child(button("Install", theme.accent, theme).on_mouse_down(
                    MouseButton::Left,
                    cx.listener({
                        let id = id.clone();
                        move |_this, _e, window, cx| actions::install_ext(window, cx, id.clone())
                    }),
                )),
        );
    }

    root = root.child(
        div()
            .text_xs()
            .text_color(theme.text_muted)
            .child(format!("INSTALLED ({})", p.rows.len())),
    );
    for row in p.rows.iter() {
        root = root.child(render_row(row, theme, cx));
    }
    root
}

fn render_row(row: &Row, theme: &Theme, cx: &mut Context<HadesAppView>) -> impl IntoElement {
    let (id, cmd) = (row.id.clone(), row.command.clone());
    let mut c = div()
        .flex()
        .flex_col()
        .gap_1()
        .p_1p5()
        .rounded(px(3.0))
        .bg(theme.bg_card)
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.text_primary)
                .child(format!(
                    "{}  v{}  by {}",
                    row.id, row.version, row.publisher
                )),
        )
        .child(
            div()
                .text_xs()
                .text_color(if row.status.starts_with("server: approved") {
                    theme.status_green
                } else {
                    theme.status_yellow
                })
                .child(row.status.clone()),
        );
    if let Some(cmd) = &cmd {
        c = c.child(
            div()
                .text_xs()
                .text_color(theme.text_subtle)
                .child(format!("command: {cmd}")),
        );
    }
    let mut btns = div().flex().flex_row().gap_2();
    if let (true, Some(cmd)) = (row.awaiting_approval && row.enabled, cmd) {
        btns = btns.child(
            button("Approve and run server", theme.status_green, theme).on_mouse_down(
                MouseButton::Left,
                cx.listener({
                    let id = id.clone();
                    move |this, _e, _w, cx| actions::approve(this, cx, &id, &cmd)
                }),
            ),
        );
    }
    let on = row.enabled;
    btns = btns
        .child(
            button(
                if on { "Disable" } else { "Enable" },
                theme.text_muted,
                theme,
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener({
                    let id = id.clone();
                    move |this, _e, _w, cx| actions::set_enabled(this, cx, &id, !on)
                }),
            ),
        )
        .child(button("Uninstall", theme.status_red, theme).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _e, _w, cx| actions::uninstall(this, cx, &id)),
        ));
    c.child(btns)
}
