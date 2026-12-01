use super::*;

pub(super) fn intruder_status_color(code: u16) -> Rgba {
    if code == 0 {
        rgb(0xf87171)
    } else if code >= 500 {
        rgb(0xef4444)
    } else if code >= 400 {
        rgb(0xf97316)
    } else if code >= 300 {
        rgb(0xeab308)
    } else {
        rgb(0x22c55e)
    }
}

const INTRUDER_URL: &str = "https://target/path?id=§";
const INTRUDER_METHODS: [&str; 5] = ["GET", "POST", "PUT", "PATCH", "DELETE"];

pub(super) fn render_intruder_tab(
    state: &HadesNativeState,
    intruder: &IntruderTabState,
    theme: &crate::theme::Theme,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let _ = state;

    let method = intruder.method.clone();
    let anomaly_set: std::collections::HashSet<usize> = intruder
        .result
        .as_ref()
        .map(|r| r.anomalies.iter().copied().collect())
        .unwrap_or_default();
    let rows: Vec<&::engine::intruder::IntruderHit> = match intruder.result.as_ref() {
        Some(r) if intruder.only_anomalies => r
            .hits
            .iter()
            .filter(|h| anomaly_set.contains(&h.index))
            .collect(),
        Some(r) => r.hits.iter().collect(),
        None => Vec::new(),
    };

    div()
        .flex()
        .flex_col()
        .gap_3()
        .child(intruder_form(intruder, method.clone(), theme, cx))
        .children(intruder.result.as_ref().map(|r| {
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2p5()
                .px_3()
                .py_1p5()
                .rounded(px(6.0))
                .bg(theme.bg_card)
                .border_1()
                .border_color(theme.border_subtle)
                .text_xs()
                .text_color(theme.text_primary)
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_primary)
                        .child(format!("{} requests", r.total)),
                )
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(if r.anomalies.is_empty() {
                            theme.text_muted
                        } else {
                            rgb(0xeab308)
                        })
                        .child(format!("{} anomalies", r.anomalies.len())),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_1p5()
                        .px_2()
                        .py_0p5()
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .bg(if intruder.only_anomalies {
                            theme.bg_raised
                        } else {
                            theme.bg_card
                        })
                        .border_1()
                        .border_color(theme.border_subtle)
                        .text_xs()
                        .text_color(if intruder.only_anomalies {
                            theme.text_primary
                        } else {
                            theme.text_muted
                        })
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|_this, _event, _window, cx| {
                                if let Ok(mut a) = get_apex_state().lock() {
                                    a.intruder.only_anomalies = !a.intruder.only_anomalies;
                                }
                                cx.notify();
                            }),
                        )
                        .child("anomalies only"),
                )
        }))
        .child(intruder_results(&anomaly_set, &rows, theme))
        .into_any_element()
}


fn intruder_results(anomaly_set: &std::collections::HashSet<usize>, rows: &[&::engine::intruder::IntruderHit], theme: &Th) -> impl IntoElement {
    div()
                .flex()
                .flex_col()
                .flex_1()
                .rounded(px(6.0))
                .bg(theme.bg_card)
                .border_1()
                .border_color(theme.border_subtle)
                .children(if rows.is_empty() {
                    vec![div()
                        .p_4()
                        .text_xs()
                        .opacity(0.5)
                        .text_color(theme.text_muted)
                        .child(
                            "Define an injection point and payloads, then Attack. Outliers in status/length get flagged.",
                        )
                        .into_any_element()]
                } else {
                    rows.iter()
                        .map(|h| {
                            let anom = anomaly_set.contains(&h.index);
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .px_3()
                                .py_1p5()
                                .border_b_1()
                                .border_color(theme.border_subtle)
                                .text_xs()
                                .bg(if anom {
                                    rgb(0xeab308).opacity(0.08)
                                } else {
                                    rgba(0x00000000)
                                })
                                .child(
                                    div()
                                        .w(px(28.0))
                                        .text_xs()
                                        .opacity(0.5)
                                        .text_color(theme.text_muted)
                                        .child(format!("{}", h.index)),
                                )
                                .child(
                                    div()
                                        .w(px(32.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(intruder_status_color(h.status))
                                        .child(if h.status == 0 {
                                            "ERR".to_string()
                                        } else {
                                            format!("{}", h.status)
                                        }),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .overflow_hidden()
                                        .font_family("Cascadia Code, Consolas, monospace")
                                        .text_xs()
                                        .text_color(theme.text_primary)
                                        .child(
                                            div().truncate().child(h.payload.clone()),
                                        ),
                                )
                                .children(h.grep_match.then(|| {
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(0x22c55e))
                                        .child("MATCH")
                                }))
                                .child(
                                    div()
                                        .w(px(64.0))
                                        .text_xs()
                                        .opacity(0.6)
                                        .text_color(theme.text_muted)
                                        .child(format!("{}b", h.length)),
                                )
                                .child(
                                    div()
                                        .w(px(44.0))
                                        .text_xs()
                                        .opacity(0.4)
                                        .text_color(theme.text_muted)
                                        .child(format!("{}ms", h.duration_ms)),
                                )
                                .into_any_element()
                        })
                        .collect()
                })
}

fn intruder_form(intruder: &IntruderTabState, method: String, theme: &Th, cx: &mut Context<HadesAppView>) -> impl IntoElement {
    div()
                .flex()
                .flex_col()
                .p_2p5()
                .rounded(px(6.0))
                .bg(theme.bg_card)
                .border_1()
                .border_color(theme.border_subtle)
                .gap_1p5()
                .child(intruder_method_row(method.clone(), theme, cx))
                .child(
                    div()
                        .text_xs()
                        .opacity(0.55)
                        .text_color(theme.text_muted)
                        .child("Put § where each payload goes (url, headers, or body)."),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .p_2()
                                .rounded(px(4.0))
                                .bg(rgb(0x0e1014))
                                .border_1()
                                .border_color(theme.border_subtle)
                                .font_family("Cascadia Code, Consolas, monospace")
                                .text_xs()
                                .text_color(theme.text_muted)
                                .child("1\n2\n3\n0\n-1\n9999999"),
                        )
                        .child(
                            div()
                                .flex_1()
                                .p_2()
                                .rounded(px(4.0))
                                .bg(rgb(0x0e1014))
                                .border_1()
                                .border_color(theme.border_subtle)
                                .font_family("Cascadia Code, Consolas, monospace")
                                .text_xs()
                                .text_color(theme.text_muted)
                                .child("User-Agent: HADES-Intruder/1.0"),
                        ),
                )
                .child(intruder_url_row(intruder, theme, cx))
                .children((!intruder.error.is_empty()).then(|| {
                    div()
                        .mt_1()
                        .text_xs()
                        .text_color(rgb(0xf87171))
                        .child(intruder.error.clone())
                }))
}

fn intruder_url_row(intruder: &IntruderTabState, theme: &Th, cx: &mut Context<HadesAppView>) -> impl IntoElement {
    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .px_2()
                                .py_1()
                                .rounded(px(4.0))
                                .bg(theme.bg_input)
                                .border_1()
                                .border_color(theme.border_subtle)
                                .text_xs()
                                .text_color(theme.text_subtle)
                                .child("grep match (optional)"),
                        )
                        .child(if intruder.busy {
                            div()
                                .px_3()
                                .py_1()
                                .rounded(px(4.0))
                                .bg(theme.bg_raised)
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_muted)
                                .child("Running…")
                                .into_any_element()
                        } else {
                            div()
                                .px_3()
                                .py_1()
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .bg(rgb(0x0e639c))
                                .hover(|s| s.opacity(0.85))
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0xffffff))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|_this, _event, _window, cx| {
                                        let method;
                                        {
                                            let mut a = get_apex_state().lock().unwrap_or_else(|p| p.into_inner());
                                            if a.intruder.busy {
                                                return;
                                            }
                                            a.intruder.busy = true;
                                            a.intruder.error.clear();
                                            a.intruder.result = None;
                                            method = a.intruder.method.clone();
                                        }
                                        let apex = get_apex_state();
                                        std::thread::Builder::new()
                                            .name("intruder-run".to_string())
                                            .spawn(move || {
                                                let rt = tokio::runtime::Builder::new_current_thread()
                                                    .enable_all()
                                                    .build();
                                                if let Ok(rt) = rt {
                                                    let req =
                                                        ::engine::intruder::IntruderRequest {
                                                            method: method.clone(),
                                                            url: INTRUDER_URL.to_string(),
                                                            headers: vec![(
                                                                "User-Agent".to_string(),
                                                                "HADES-Intruder/1.0".to_string(),
                                                            )],
                                                            body: String::new(),
                                                            payloads: vec![
                                                                "1".to_string(),
                                                                "2".to_string(),
                                                                "3".to_string(),
                                                                "0".to_string(),
                                                                "-1".to_string(),
                                                                "9999999".to_string(),
                                                            ],
                                                            grep: None,
                                                            follow_redirects: false,
                                                            concurrency: Some(10),
                                                        };
                                                    let result = rt.block_on(async {
                                                        ::engine::intruder::run(req).await
                                                    });
                                                    if let Ok(mut a) = apex.lock() {
                                                        a.intruder.busy = false;
                                                        match result {
                                                            Ok(r) => a.intruder.result = Some(r),
                                                            Err(e) => a.intruder.error = e,
                                                        }
                                                    }
                                                }
                                            })
                                            .ok();
                                        cx.notify();
                                    }),
                                )
                                .child("Attack")
                                .into_any_element()
                        })
}

fn intruder_method_row(method: String, theme: &Th, cx: &mut Context<HadesAppView>) -> impl IntoElement {
    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .px_2()
                                .py_1()
                                .rounded(px(4.0))
                                .bg(theme.bg_input)
                                .border_1()
                                .border_color(theme.border_subtle)
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.bg_hover))
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_primary)
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|_this, _event, _window, cx| {
                                        if let Ok(mut a) = get_apex_state().lock() {
                                            let next = INTRUDER_METHODS
                                                .iter()
                                                .position(|m| *m == a.intruder.method)
                                                .map(|i| INTRUDER_METHODS[(i + 1)
                                                    % INTRUDER_METHODS.len()])
                                                .unwrap_or("GET");
                                            a.intruder.method = next.to_string();
                                        }
                                        cx.notify();
                                    }),
                                )
                                .child(method),
                        )
                        .child(
                            div()
                                .flex_1()
                                .px_2()
                                .py_1()
                                .rounded(px(4.0))
                                .bg(theme.bg_input)
                                .border_1()
                                .border_color(theme.border_subtle)
                                .text_xs()
                                .text_color(theme.text_primary)
                                .child(INTRUDER_URL),
                        )
}
