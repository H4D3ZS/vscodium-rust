// Reusable GPUI UI component primitives.
// Provides factory functions for common UI elements used across all panels:
// badge_pill, section_header, icon_button, toggle_button, separator, card_container.
// This eliminates hundreds of lines of duplicated styling across panel modules.

use crate::theme::Theme;
use crate::ui::icons::{icon_14, ui_icon, IconName};
use gpui_kit::gpui::*;

// ─── Glow & Shadows ─────────────────────────────────────────────────────────
// Single soft box-shadow for hover/active glows. Feed via `.shadow(glow_shadow(..))`.

pub fn glow_shadow(color: impl Into<Hsla>, offset_y: f32, blur: f32) -> Vec<BoxShadow> {
    vec![BoxShadow::new(px(0.), px(offset_y), color.into()).blur_radius(px(blur))]
}

pub fn drop_shadow(shadow_soft: impl Into<Hsla>) -> Vec<BoxShadow> {
    vec![BoxShadow::new(px(0.), px(4.), shadow_soft.into()).blur_radius(px(12.))]
}

// ─── Badge Pill ─────────────────────────────────────────────────────────────
// A small colored badge (e.g., "3" for git changes, "Auto" for mode indicators).

pub fn badge_pill(label: &str, bg: Rgba, fg: Rgba) -> impl IntoElement {
    div()
        .px_1p5()
        .py_0p5()
        .rounded(px(3.5))
        .bg(bg)
        .text_color(fg)
        .text_xs()
        .font_weight(FontWeight::BOLD)
        .child(label.to_string())
}

// ─── Status Dot ─────────────────────────────────────────────────────────────
// A small colored circle indicator (green = active, yellow = warning, etc.)

pub fn status_dot(color: Rgba) -> impl IntoElement {
    div().w(px(8.0)).h(px(8.0)).rounded_full().bg(color)
}

// ─── Section Header ─────────────────────────────────────────────────────────
// Collapsible section header matching VSCode/Cursor sidebar sections.

pub fn section_header(title: &str, is_expanded: bool, theme: &Theme) -> impl IntoElement {
    let chevron = if is_expanded { "▾" } else { "▸" };

    div()
        .flex()
        .flex_row()
        .items_center()
        .h(px(24.0))
        .px_2()
        .cursor_pointer()
        .hover(|s| s.bg(theme.bg_hover))
        .child(
            div()
                .text_xs()
                .text_color(theme.text_muted)
                .mr_1()
                .child(chevron.to_string()),
        )
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(theme.text_muted)
                .child(title.to_string()),
        )
}

// ─── Icon Button ────────────────────────────────────────────────────────────
// Clickable icon with hover background. Used for toolbar actions.

pub fn icon_button(icon: IconName, color: Rgba, theme: &Theme) -> impl IntoElement {
    div()
        .p_1()
        .rounded(px(3.0))
        .cursor_pointer()
        .hover(|s| s.bg(theme.bg_hover))
        .child(icon_14(icon, color))
}

// ─── Clickable Icon ───────────────────────────────────────────────────────────
// A 12px icon that brightens to `theme.text_primary` on hover and runs `handler`
// on click. The interactive counterpart to `icon_button`; build `handler` with
// `cx.listener(..)` at the call site. Used by every panel header/toolbar.

pub fn clickable_icon(
    icon: IconName,
    color: impl Into<Rgba>,
    theme: &Theme,
    handler: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let hover = theme.text_primary;
    div()
        .cursor_pointer()
        .hover(move |s| s.text_color(hover))
        .on_mouse_down(MouseButton::Left, handler)
        .child(ui_icon(icon, 12.0, color.into()))
}

// ─── Card Container ─────────────────────────────────────────────────────────
// Rounded card with border, used for mission buttons, agent cards, etc.

pub fn card(theme: &Theme) -> Div {
    div()
        .p_3()
        .rounded(px(6.0))
        .bg(theme.bg_card)
        .border_1()
        .border_color(theme.border_subtle)
}

// ─── Input Box ──────────────────────────────────────────────────────────────
// Styled text input container matching VSCode/Cursor input fields.

pub fn input_box(placeholder: &str, value: &str, theme: &Theme) -> impl IntoElement {
    div()
        .flex()
        .flex_row()
        .items_center()
        .h(px(28.0))
        .px_2()
        .rounded(px(4.0))
        .bg(theme.bg_input)
        .border_1()
        .border_color(theme.border_subtle)
        .text_xs()
        .text_color(if value.is_empty() {
            theme.text_subtle
        } else {
            theme.text_primary
        })
        .child(if value.is_empty() {
            placeholder.to_string()
        } else {
            value.to_string()
        })
}

// ─── Progress Bar ───────────────────────────────────────────────────────────

pub fn progress_bar(fraction: f32, color: Rgba, theme: &Theme) -> impl IntoElement {
    let _pct = (fraction.clamp(0.0, 1.0) * 100.0) as i32;
    div()
        .w_full()
        .h(px(4.0))
        .rounded_full()
        .bg(theme.bg_input)
        .child(
            div()
                .h_full()
                .rounded_full()
                .bg(color)
                .w(relative(fraction)),
        )
}

// ─── Empty State ────────────────────────────────────────────────────────────
// Centered placeholder text for empty panels.

pub fn empty_state(message: &str, theme: &Theme) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .justify_center()
        .size_full()
        .text_xs()
        .text_color(theme.text_subtle)
        .child(message.to_string())
}
