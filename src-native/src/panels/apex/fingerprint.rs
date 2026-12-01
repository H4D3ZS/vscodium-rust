use super::*;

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

pub(super) fn fingerprint_store(
) -> Result<&'static ::engine::domain::fingerprint::FingerprintStore, String> {
    use ::engine::domain::fingerprint::FingerprintStore;
    use std::sync::OnceLock;
    static STORE: OnceLock<Result<FingerprintStore, String>> = OnceLock::new();
    STORE
        .get_or_init(|| {
            let path = std::env::var("USERPROFILE")
                .or_else(|_| std::env::var("HOME"))
                .map(|h| {
                    std::path::PathBuf::from(h)
                        .join(".cyber-ifrit")
                        .join("fingerprint.sqlite3")
                })
                .map_err(|_| "no home directory — cannot locate fingerprint.sqlite3".to_string())?;
            FingerprintStore::open(&path).map_err(|e| e.to_string())
        })
        .as_ref()
        .map_err(|e| e.clone())
}

pub(super) fn render_fingerprint_tab(
    theme: &crate::theme::Theme,
    _cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let (components, vulns, payout_stats, err) = match fingerprint_store() {
        Ok(s) => (
            s.list_components().unwrap_or_default(),
            s.list_vulns().unwrap_or_default(),
            s.payout_stats().unwrap_or_default(),
            None,
        ),
        Err(e) => (vec![], vec![], vec![], Some(e)),
    };

    div()
        .flex()
        .flex_col()
        .gap_3()
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::BOLD)
                .text_color(theme.text_primary)
                .child("Cross-App Vulnerability Fingerprint Network"),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.text_muted)
                .child("Persistent store of component + vuln fingerprints decoupled from the app they were first found in. Add entries as you confirm bugs elsewhere to build it up over time."),
        )
        .children(err.map(|e| {
            div()
                .p_2()
                .rounded(px(6.0))
                .bg(theme.status_red.opacity(0.1))
                .text_xs()
                .text_color(theme.status_red)
                .child(format!("Store unavailable: {e}"))
        }))
        .child(
            div()
                .flex()
                .flex_row()
                .gap_2()
                .child(fingerprint_stat_card("Components", components.len(), theme))
                .child(fingerprint_stat_card("Vuln Patterns", vulns.len(), theme)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1p5()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.text_primary)
                        .child("Payout History by Vuln Class"),
                )
                .children(if payout_stats.is_empty() {
                    vec![div().text_xs().text_color(theme.text_muted).child("No recorded payouts yet.").into_any_element()]
                } else {
                    payout_stats
                        .into_iter()
                        .map(|(class, count, total)| {
                            div()
                                .flex()
                                .flex_row()
                                .justify_between()
                                .p_1p5()
                                .rounded(px(4.0))
                                .bg(theme.bg_card)
                                .text_xs()
                                .child(div().text_color(theme.text_primary).child(format!("{class:?}")))
                                .child(div().text_color(theme.text_muted).child(format!("{count} matches · ${total:.0}")))
                                .into_any_element()
                        })
                        .collect()
                }),
        )
}

pub(super) fn fingerprint_stat_card(
    label: &'static str,
    count: usize,
    theme: &crate::theme::Theme,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .p_2p5()
        .rounded(px(6.0))
        .bg(theme.bg_card)
        .border_1()
        .border_color(theme.border_subtle)
        .flex_1()
        .child(
            div()
                .text_lg()
                .font_weight(FontWeight::BOLD)
                .text_color(theme.text_primary)
                .child(count.to_string()),
        )
        .child(div().text_xs().text_color(theme.text_muted).child(label))
}
