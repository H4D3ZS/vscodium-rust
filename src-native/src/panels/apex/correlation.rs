use super::*;

pub(super) fn correlation_engine(
) -> &'static std::sync::Mutex<::engine::domain::correlation::CorrelationEngine> {
    use ::engine::domain::correlation::CorrelationEngine;
    use std::sync::{Mutex, OnceLock};
    static E: OnceLock<Mutex<CorrelationEngine>> = OnceLock::new();
    E.get_or_init(|| Mutex::new(CorrelationEngine::new()))
}

/// Feeds the correlation engine from data this shell already has on hand: the
/// last MobHunt scan's secret-shaped findings (as static findings) and every
/// flow the Intercept Proxy has captured (as network events). Running this
/// after a scan + some proxy traffic is what turns "MobHunt flagged a secret"
/// into "and it was confirmed live on the wire" — the engine's whole point.
pub(super) fn sync_correlation_from_sources() -> usize {
    use ::engine::domain::correlation::{NetworkEvent, StaticFinding, StaticKind};

    let mut engine = correlation_engine()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let before = engine.findings().len();

    if let Ok(apex) = get_apex_state().lock() {
        if let Some(report) = &apex.last_scan_report {
            for f in &report.findings {
                let haystack = format!("{} {}", f.title, f.vuln_class).to_lowercase();
                let looks_secret = [
                    "secret",
                    "credential",
                    "token",
                    "api key",
                    "apikey",
                    "private key",
                ]
                .iter()
                .any(|k| haystack.contains(k));
                let value = f.snippet.trim();
                if looks_secret && value.len() >= 6 {
                    engine.ingest_static(StaticFinding {
                        id: f.id.clone(),
                        kind: StaticKind::HardcodedSecret,
                        value: value.to_string(),
                        location: f.file_path.clone(),
                    });
                }
            }
        }
    }

    for flow in ::engine::domain::security::intercept_proxy::list_flows(500) {
        engine.ingest_network(NetworkEvent {
            id: flow.id.to_string(),
            method: flow.method.clone(),
            url: flow.url.clone(),
            headers: flow.req_headers.clone(),
            body: flow.req_body_preview.clone(),
            timestamp_ms: flow.timestamp_ms as i64,
        });
    }

    engine.findings().len().saturating_sub(before)
}

pub(super) fn render_correlation_tab(
    theme: &crate::theme::Theme,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let findings = correlation_engine()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .findings();

    div()
        .flex()
        .flex_col()
        .gap_3()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.text_primary)
                        .child("Live Correlation Engine"),
                )
                .child(
                    div()
                        .px_2p5()
                        .py_1()
                        .rounded(px(4.0))
                        .bg(theme.accent)
                        .hover(|s| s.bg(theme.accent_hover))
                        .cursor_pointer()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(0xffffff))
                        .child("Sync from MobHunt + Proxy")
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _e, _w, cx| {
                            let new_count = sync_correlation_from_sources();
                            this.state.toast_manager.push_info(&format!("Correlation sync: {new_count} new finding(s)"));
                            cx.notify();
                        })),
                ),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.text_muted)
                .child("Cross-references MobHunt's last scan's secret-shaped findings against every flow the Intercept Proxy has captured — turning \"a secret was flagged\" into \"and it was confirmed live on the wire.\""),
        )
        .children(if findings.is_empty() {
            vec![div()
                .p_3()
                .rounded(px(6.0))
                .bg(theme.bg_card)
                .text_xs()
                .text_color(theme.text_muted)
                .child("No correlated findings yet. Run a MobHunt scan, capture some traffic in Intercept, then press Sync.")
                .into_any_element()]
        } else {
            findings
                .into_iter()
                .map(|f| {
                    let sev_color = match f.severity {
                        ::engine::domain::correlation::Severity::Critical => rgb(0xb91c1cu32),
                        ::engine::domain::correlation::Severity::High => rgb(0xef4444u32),
                        ::engine::domain::correlation::Severity::Medium => rgb(0xf97316u32),
                        ::engine::domain::correlation::Severity::Low => rgb(0xeab308u32),
                        ::engine::domain::correlation::Severity::Info => rgb(0x64748bu32),
                    };
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .p_2p5()
                        .rounded(px(6.0))
                        .bg(theme.bg_card)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .child(div().w(px(8.0)).h(px(8.0)).rounded_full().bg(sev_color))
                                .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(theme.text_primary).child(f.title.clone()))
                                .child(div().text_xs().text_color(theme.text_muted).child(format!("×{}", f.occurrences))),
                        )
                        .child(div().text_xs().text_color(theme.text_muted).child(f.summary.clone()))
                        .child(div().text_xs().text_color(theme.text_subtle).child(format!("{:?} confidence · score {:.0}", f.confidence, f.score)))
                        .into_any_element()
                })
                .collect()
        })
}
