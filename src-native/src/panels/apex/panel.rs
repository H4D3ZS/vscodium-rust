use super::*;

pub fn render_apex_panel(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;
    let apex = get_apex_state().lock().unwrap_or_else(|p| p.into_inner());
    let active_tab = apex.active_tab;
    div()
        .flex()
        .flex_col()
        .size_full()
        .bg(theme.bg_sidebar)
        .child(render_tab_bar(active_tab, apex.findings.len(), theme, cx))
        .child(
            div()
                .id("apex_panel_scroll")
                .flex()
                .flex_col()
                .flex_1()
                .overflow_y_scroll()
                .p_3()
                .gap_3()
                .child(render_tab_body(state, &apex, theme, cx)),
        )
}

fn render_tab_bar(
    active: ApexSubTab,
    findings: usize,
    theme: &Th,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let tabs: [(String, ApexSubTab); 11] = [
        ("OVERVIEW".into(), ApexSubTab::Overview),
        (format!("SECRETS ({findings})"), ApexSubTab::Scanner),
        ("ARSENAL".into(), ApexSubTab::Arsenal),
        ("INTERCEPT".into(), ApexSubTab::Intercept),
        ("REPEATER".into(), ApexSubTab::Repeater),
        ("INTRUDER".into(), ApexSubTab::Intruder),
        ("OAST".into(), ApexSubTab::Oast),
        ("SENTINEL".into(), ApexSubTab::Sentinel),
        ("JAILBREAK".into(), ApexSubTab::Jailbreak),
        ("FINGERPRINT".into(), ApexSubTab::Fingerprint),
        ("CORRELATION".into(), ApexSubTab::Correlation),
    ];
    let mut row = div().flex().flex_row().items_center().gap_1p5();
    for (label, tab) in tabs {
        row = row.child(apex_tab_button(label, tab, active, theme, cx));
    }
    row = row
        .child(apex_tab_button(
            "BUNDLE INTEL",
            ApexSubTab::BundleIntel,
            active,
            theme,
            cx,
        ))
        .child(crate::panels::opencyber::tab_button(active, theme, cx));
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .h(px(35.0))
        .px_2p5()
        .border_b_1()
        .border_color(theme.border_subtle)
        .child(row)
        .child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .text_color(theme.status_green)
                .child(icon_12(IconName::ShieldCheck, theme.status_green))
                .child("Active"),
        )
}

fn render_tab_body(
    state: &HadesNativeState,
    apex: &ApexState,
    theme: &Th,
    cx: &mut Context<HadesAppView>,
) -> AnyElement {
    match apex.active_tab {
        ApexSubTab::Overview => render_overview_tab(state, theme).into_any_element(),
        ApexSubTab::Scanner => {
            render_scanner_tab(state, &apex.findings, apex.files_scanned, theme, cx)
                .into_any_element()
        }
        ApexSubTab::Arsenal => render_arsenal_tab(theme).into_any_element(),
        ApexSubTab::Intercept => render_intercept_tab(apex, theme, cx).into_any_element(),
        ApexSubTab::Repeater => render_repeater_tab(apex, theme, cx).into_any_element(),
        ApexSubTab::Intruder => {
            render_intruder_tab(state, &apex.intruder, theme, cx).into_any_element()
        }
        ApexSubTab::Oast => render_oast_tab(state, &apex.oast, theme, cx).into_any_element(),
        ApexSubTab::Sentinel => render_sentinel_tab(apex, theme, cx).into_any_element(),
        ApexSubTab::Jailbreak => {
            render_jailbreak_tab(apex, theme, &apex.jb_console, cx).into_any_element()
        }
        ApexSubTab::Fingerprint => render_fingerprint_tab(theme, cx).into_any_element(),
        ApexSubTab::Correlation => render_correlation_tab(theme, cx).into_any_element(),
        ApexSubTab::BundleIntel => {
            render_bundle_intel_tab(state, apex, theme, cx).into_any_element()
        }
        ApexSubTab::OpenCyber => crate::panels::opencyber::render_tab(state, cx),
    }
}

pub(super) fn apex_tab_button(
    label: impl Into<SharedString>,
    tab: ApexSubTab,
    active_tab: ApexSubTab,
    theme: &Th,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let is_sel = active_tab == tab;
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
            cx.listener(move |_this, _event, _window, cx| {
                if let Ok(mut a) = get_apex_state().lock() {
                    a.active_tab = tab;
                }
                cx.notify();
            }),
        )
        .child(label.into())
}
