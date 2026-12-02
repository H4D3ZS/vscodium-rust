//! Rendering for the "VS Code (Open VSX)" section.

use super::{actions, panel, Row};
use crate::app_state::HadesNativeState;
use crate::panels::extensions::{format_downloads, format_rating};
use crate::theme::Theme;
use crate::HadesAppView;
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

pub fn render_marketplace(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    use crate::ui::icons::{icon_12, IconName};

    let theme = &state.theme;
    let p = panel();
    let searched = p.searched_query.as_deref();
    let action_status = if p.busy.is_empty() {
        &p.message
    } else {
        &p.busy
    };
    let title = if searched.is_some() {
        "Search results"
    } else {
        "Suggested language tools"
    };

    let rows = marketplace_rows(state, cx);

    div()
        .flex()
        .flex_col()
        .min_w_0()
        .gap_1()
        .child(
            div()
                .flex()
                .items_center()
                .gap_1p5()
                .px_1()
                .py_1()
                .child(icon_12(IconName::Package, theme.accent))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_primary)
                        .child(title),
                ),
        )
        .children((!action_status.is_empty()).then(|| {
            div()
                .px_1()
                .text_xs()
                .text_color(theme.text_muted)
                .child(action_status.clone())
        }))
        .children(p.searching.then(|| {
            div()
                .px_1()
                .text_xs()
                .text_color(theme.text_muted)
                .child("Searching Open VSX…")
        }))
        .children((!p.search_message.is_empty()).then(|| {
            div()
                .px_1()
                .text_xs()
                .text_color(theme.text_muted)
                .child(p.search_message.clone())
        }))
        .children(rows)
}

fn marketplace_rows(state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> Vec<AnyElement> {
    let p = panel();
    if p.searched_query.is_some() {
        p.results
            .iter()
            .map(|entry| {
                let name = entry
                    .display_name
                    .as_deref()
                    .filter(|name| !name.is_empty())
                    .unwrap_or(&entry.name);
                let mut details = entry.namespace.clone();
                if entry.download_count > 0 {
                    details.push_str(&format!(
                        " · {} downloads",
                        format_downloads(entry.download_count)
                    ));
                }
                if let Some(rating) = entry.average_rating.filter(|rating| *rating > 0.0) {
                    details.push_str(&format!(" · ★ {}", format_rating(rating)));
                }
                package_row(
                    entry.id(),
                    name,
                    entry.description.as_deref(),
                    details,
                    state,
                    &p.rows,
                    cx,
                )
                .into_any_element()
            })
            .collect()
    } else {
        p.known_ids
            .iter()
            .take(16)
            .filter_map(|id| {
                let (publisher, name) = id.split_once('.')?;
                Some(
                    package_row(id.clone(), name, None, publisher.to_owned(), state, &p.rows, cx)
                        .into_any_element(),
                )
            })
            .collect()
    }
}

fn package_row(
    id: String,
    name: &str,
    description: Option<&str>,
    details: String,
    state: &HadesNativeState,
    rows: &[Row],
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    use crate::ui::icons::{icon_14, IconName};

    let theme = &state.theme;
    let installed = rows.iter().any(|row| row.id.eq_ignore_ascii_case(&id))
        || state
            .vsx
            .installed
            .iter()
            .any(|manifest| manifest.id().eq_ignore_ascii_case(&id));
    div()
        .flex()
        .items_start()
        .gap_2()
        .min_w_0()
        .px_1()
        .py_1p5()
        .border_b_1()
        .border_color(theme.border_subtle)
        .child(
            div()
                .flex_shrink_0()
                .pt_0p5()
                .child(icon_14(IconName::Package, theme.accent)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_0p5()
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_primary)
                        .child(name.to_owned()),
                )
                .children(description.map(|text| {
                    div()
                        .min_w_0()
                        .truncate()
                        .text_xs()
                        .text_color(theme.text_muted)
                        .child(text.to_owned())
                }))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_xs()
                        .text_color(theme.text_subtle)
                        .child(details),
                ),
        )
        .child(if installed {
            div()
                .text_xs()
                .text_color(theme.text_subtle)
                .child("Installed")
                .into_any_element()
        } else {
            button("Install", theme.accent, theme)
                .flex_shrink_0()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |_, _, window, cx| {
                        actions::install_ext(window, cx, id.clone());
                    }),
                )
                .into_any_element()
        })
}

pub fn render_installed(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;
    let p = panel();
    div()
        .flex()
        .flex_col()
        .gap_1p5()
        .children(
            (p.rows.is_empty() && state.vsx.installed.is_empty()).then(|| {
                div()
                    .p_2()
                    .text_xs()
                    .text_color(theme.text_muted)
                    .child("No extensions installed")
            }),
        )
        .children(p.rows.iter().map(|row| render_row(row, theme, cx)))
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
    let mut btns = div().flex().flex_row().flex_wrap().gap_2();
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
