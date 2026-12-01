use super::*;

pub fn render_apex_panel(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;
    let apex = get_apex_state().lock().unwrap_or_else(|p| p.into_inner());
    let active_tab = apex.active_tab;
    let findings_count = apex.findings.len();
    let scanned_count = apex.files_scanned;

    div()
        .flex()
        .flex_col()
        .size_full()
        .bg(theme.bg_sidebar)
        // Top Toolbar: Subtabs (Overview, Secret Scanner, Arsenal)
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .h(px(35.0))
                .px_2p5()
                .border_b_1()
                .border_color(theme.border_subtle)
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_1p5()
                        .child({
                            let is_sel = active_tab == ApexSubTab::Overview;
                            div()
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .bg(if is_sel {
                                    theme.bg_raised
                                } else {
                                    theme.bg_sidebar
                                })
                                .text_color(if is_sel {
                                    theme.text_primary
                                } else {
                                    theme.text_muted
                                })
                                .text_xs()
                                .font_weight(if is_sel {
                                    FontWeight::BOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .hover(|s| s.bg(theme.bg_hover))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|_this, _event, _window, cx| {
                                        if let Ok(mut a) = get_apex_state().lock() {
                                            a.active_tab = ApexSubTab::Overview;
                                        }
                                        cx.notify();
                                    }),
                                )
                                .child("OVERVIEW")
                        })
                        .child({
                            let is_sel = active_tab == ApexSubTab::Scanner;
                            div()
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .bg(if is_sel {
                                    theme.bg_raised
                                } else {
                                    theme.bg_sidebar
                                })
                                .text_color(if is_sel {
                                    theme.text_primary
                                } else {
                                    theme.text_muted
                                })
                                .text_xs()
                                .font_weight(if is_sel {
                                    FontWeight::BOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .hover(|s| s.bg(theme.bg_hover))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|_this, _event, _window, cx| {
                                        if let Ok(mut a) = get_apex_state().lock() {
                                            a.active_tab = ApexSubTab::Scanner;
                                        }
                                        cx.notify();
                                    }),
                                )
                                .child(format!("SECRETS ({findings_count})"))
                        })
                        .child({
                            let is_sel = active_tab == ApexSubTab::Arsenal;
                            div()
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .bg(if is_sel {
                                    theme.bg_raised
                                } else {
                                    theme.bg_sidebar
                                })
                                .text_color(if is_sel {
                                    theme.text_primary
                                } else {
                                    theme.text_muted
                                })
                                .text_xs()
                                .font_weight(if is_sel {
                                    FontWeight::BOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .hover(|s| s.bg(theme.bg_hover))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|_this, _event, _window, cx| {
                                        if let Ok(mut a) = get_apex_state().lock() {
                                            a.active_tab = ApexSubTab::Arsenal;
                                        }
                                        cx.notify();
                                    }),
                                )
                                .child("ARSENAL")
                        })
                        .child({
                            let is_sel = active_tab == ApexSubTab::Intercept;
                            div()
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .bg(if is_sel {
                                    theme.bg_raised
                                } else {
                                    theme.bg_sidebar
                                })
                                .text_color(if is_sel {
                                    theme.text_primary
                                } else {
                                    theme.text_muted
                                })
                                .text_xs()
                                .font_weight(if is_sel {
                                    FontWeight::BOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .hover(|s| s.bg(theme.bg_hover))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|_this, _event, _window, cx| {
                                        if let Ok(mut a) = get_apex_state().lock() {
                                            a.active_tab = ApexSubTab::Intercept;
                                        }
                                        cx.notify();
                                    }),
                                )
                                .child("INTERCEPT")
                        })
                        .child({
                            let is_sel = active_tab == ApexSubTab::Repeater;
                            div()
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .bg(if is_sel {
                                    theme.bg_raised
                                } else {
                                    theme.bg_sidebar
                                })
                                .text_color(if is_sel {
                                    theme.text_primary
                                } else {
                                    theme.text_muted
                                })
                                .text_xs()
                                .font_weight(if is_sel {
                                    FontWeight::BOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .hover(|s| s.bg(theme.bg_hover))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|_this, _event, _window, cx| {
                                        if let Ok(mut a) = get_apex_state().lock() {
                                            a.active_tab = ApexSubTab::Repeater;
                                        }
                                        cx.notify();
                                    }),
                                )
                                .child("REPEATER")
                        })
                        .child({
                            let is_sel = active_tab == ApexSubTab::Intruder;
                            div()
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .bg(if is_sel {
                                    theme.bg_raised
                                } else {
                                    theme.bg_sidebar
                                })
                                .text_color(if is_sel {
                                    theme.text_primary
                                } else {
                                    theme.text_muted
                                })
                                .text_xs()
                                .font_weight(if is_sel {
                                    FontWeight::BOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .hover(|s| s.bg(theme.bg_hover))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|_this, _event, _window, cx| {
                                        if let Ok(mut a) = get_apex_state().lock() {
                                            a.active_tab = ApexSubTab::Intruder;
                                        }
                                        cx.notify();
                                    }),
                                )
                                .child("INTRUDER")
                        })
                        .child({
                            let is_sel = active_tab == ApexSubTab::Oast;
                            div()
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .bg(if is_sel {
                                    theme.bg_raised
                                } else {
                                    theme.bg_sidebar
                                })
                                .text_color(if is_sel {
                                    theme.text_primary
                                } else {
                                    theme.text_muted
                                })
                                .text_xs()
                                .font_weight(if is_sel {
                                    FontWeight::BOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .hover(|s| s.bg(theme.bg_hover))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|_this, _event, _window, cx| {
                                        if let Ok(mut a) = get_apex_state().lock() {
                                            a.active_tab = ApexSubTab::Oast;
                                        }
                                        cx.notify();
                                    }),
                                )
                                .child("OAST")
                        })
                        .child({
                            let is_sel = active_tab == ApexSubTab::Sentinel;
                            div()
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .bg(if is_sel {
                                    theme.bg_raised
                                } else {
                                    theme.bg_sidebar
                                })
                                .text_color(if is_sel {
                                    theme.text_primary
                                } else {
                                    theme.text_muted
                                })
                                .text_xs()
                                .font_weight(if is_sel {
                                    FontWeight::BOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .hover(|s| s.bg(theme.bg_hover))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|_this, _event, _window, cx| {
                                        if let Ok(mut a) = get_apex_state().lock() {
                                            a.active_tab = ApexSubTab::Sentinel;
                                        }
                                        cx.notify();
                                    }),
                                )
                                .child("SENTINEL")
                        })
                        .child({
                            let is_sel = active_tab == ApexSubTab::Jailbreak;
                            div()
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .bg(if is_sel {
                                    theme.bg_raised
                                } else {
                                    theme.bg_sidebar
                                })
                                .text_color(if is_sel {
                                    theme.text_primary
                                } else {
                                    theme.text_muted
                                })
                                .text_xs()
                                .font_weight(if is_sel {
                                    FontWeight::BOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .hover(|s| s.bg(theme.bg_hover))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|_this, _event, _window, cx| {
                                        if let Ok(mut a) = get_apex_state().lock() {
                                            a.active_tab = ApexSubTab::Jailbreak;
                                        }
                                        cx.notify();
                                    }),
                                )
                                .child("JAILBREAK")
                        })
                        .child(apex_tab_button("FINGERPRINT", ApexSubTab::Fingerprint, active_tab, theme, cx))
                        .child(apex_tab_button("CORRELATION", ApexSubTab::Correlation, active_tab, theme, cx))
                        .child(apex_tab_button("BUNDLE INTEL", ApexSubTab::BundleIntel, active_tab, theme, cx))
                        .child(crate::panels::opencyber::tab_button(active_tab, theme, cx))
                        )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .text_xs()
                        .text_color(theme.status_green)
                        .child(icon_12(IconName::ShieldCheck, theme.status_green))
                        .child("Active"),
                ),
        )
        // Body Content
        .child(
            div()
                .id("apex_panel_scroll")
                .flex()
                .flex_col()
                .flex_1()
                .overflow_y_scroll()
                .p_3()
                .gap_3()
                .child(match active_tab {
                    ApexSubTab::Overview => render_overview_tab(state, theme).into_any_element(),
                    ApexSubTab::Scanner => {
                        render_scanner_tab(state, &apex.findings, scanned_count, theme, cx)
                            .into_any_element()
                    }
                    ApexSubTab::Arsenal => render_arsenal_tab(theme).into_any_element(),
                    ApexSubTab::Intercept => render_intercept_tab(&apex, theme, cx).into_any_element(),
                    ApexSubTab::Repeater => render_repeater_tab(&apex, theme, cx).into_any_element(),
                    ApexSubTab::Intruder => {
                        render_intruder_tab(state, &apex.intruder, theme, cx).into_any_element()
                    }
                    ApexSubTab::Oast => {
                        render_oast_tab(state, &apex.oast, theme, cx).into_any_element()
                    }
                    ApexSubTab::Sentinel => render_sentinel_tab(&apex, theme, cx).into_any_element(),
                    ApexSubTab::Jailbreak => {
                        render_jailbreak_tab(&apex, theme, &apex.jb_console, cx).into_any_element()
                    }
                    ApexSubTab::Fingerprint => render_fingerprint_tab(theme, cx).into_any_element(),
                    ApexSubTab::Correlation => render_correlation_tab(theme, cx).into_any_element(),
                    ApexSubTab::BundleIntel => render_bundle_intel_tab(state, &apex, theme, cx).into_any_element(),
                    ApexSubTab::OpenCyber => crate::panels::opencyber::render_tab(state, cx),
                }),
        )
}

pub(super) fn apex_tab_button(
    label: &'static str,
    tab: ApexSubTab,
    active_tab: ApexSubTab,
    theme: &crate::theme::Theme,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let is_sel = active_tab == tab;
    div()
        .px_2()
        .py_0p5()
        .rounded(px(4.0))
        .cursor_pointer()
        .bg(if is_sel { theme.bg_raised } else { theme.bg_sidebar })
        .text_color(if is_sel { theme.text_primary } else { theme.text_muted })
        .text_xs()
        .font_weight(if is_sel { FontWeight::BOLD } else { FontWeight::NORMAL })
        .hover(|s| s.bg(theme.bg_hover))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |_this, _event, _window, cx| {
                if let Ok(mut a) = get_apex_state().lock() {
                    a.active_tab = tab;
                }
                cx.notify();
            }),
        )
        .child(label)
}

// ─────────────────────────────────────────────────────────────────────────────
// FINGERPRINT NETWORK & CORRELATION ENGINE
//
// Both domain modules (domain::fingerprint, domain::correlation) are plain
// Rust with no tauri dependency, but neither was ever called from this native
// shell before — the Tauri/React build only ever exercised them through
// application/commands/{fingerprint,correlation}.rs, which is pub(crate) to
// src-tauri and therefore invisible here. These two singletons mirror that
// command layer's own lazy-init pattern directly against the domain types.
// ─────────────────────────────────────────────────────────────────────────────

