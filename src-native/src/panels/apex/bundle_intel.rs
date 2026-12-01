use super::*;

/// Scans `root` for leaked secrets in JS/webpack/vite bundle output
/// (`domain::security::chunk_secrets`, plain Rust, no tauri dependency —
/// genuinely unused anywhere in this shell before this pass despite being
/// fully `pub`). Runs on a background thread since a real `dist/`/`build/`
/// tree can be large; `ApexState.bundle_scan_running` gates the UI spinner.
pub(super) fn scan_bundle_intel_background(root: std::path::PathBuf) {
    if let Ok(mut a) = get_apex_state().lock() {
        a.bundle_scan_running = true;
    }
    std::thread::spawn(move || {
        use ::engine::domain::security::chunk_secrets;
        let result = chunk_secrets::scan_directory(&root, 2_000);
        if let Ok(mut a) = get_apex_state().lock() {
            a.bundle_scan_running = false;
            match result {
                Ok(mut summary) => {
                    chunk_secrets::dedupe_findings(&mut summary.findings);
                    a.jb_console.push(format!(
                        "[bundle-intel] scanned {} files ({} bytes): {} finding(s), {} source map(s)",
                        summary.files_scanned, summary.bytes_scanned, summary.findings.len(), summary.source_maps_found
                    ));
                    a.last_bundle_scan = Some(summary);
                }
                Err(e) => a.jb_console.push(format!("[bundle-intel:err] {e}")),
            }
        }
    });
}

pub(super) fn render_bundle_intel_tab(
    state: &HadesNativeState,
    apex: &ApexState,
    theme: &crate::theme::Theme,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let scan = apex.last_bundle_scan.clone();
    let running = apex.bundle_scan_running;
    let has_workspace = state.workspace.is_open;
    let root = state.workspace.root.clone();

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
                        .child("Bundle Intel — JS/Webpack/Vite Chunk Secret Scan"),
                )
                .child(
                    div()
                        .px_2p5()
                        .py_1()
                        .rounded(px(4.0))
                        .bg(if running || !has_workspace { theme.bg_raised } else { theme.accent })
                        .hover(|s| s.bg(theme.accent_hover))
                        .cursor_pointer()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(if running || !has_workspace { theme.text_muted } else { rgb(0xffffff) })
                        .child(if running { "Scanning…" } else { "Scan Workspace" })
                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _e, _w, cx| {
                            if this.state.workspace.is_open && !get_apex_state().lock().map(|a| a.bundle_scan_running).unwrap_or(false) {
                                scan_bundle_intel_background(root.clone());
                                this.state.toast_manager.push_info("Bundle Intel scan started");
                                cx.notify();
                            }
                        })),
                ),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.text_muted)
                .child("Scans dist/build/.next/static output in the current workspace for hardcoded API keys, tokens, and private keys leaked into shipped JS bundles — prioritizing bundler output dirs first for faster bounty triage."),
        )
        .children(if !has_workspace {
            vec![div().p_3().rounded(px(6.0)).bg(theme.bg_card).text_xs().text_color(theme.text_muted).child("Open a workspace folder first.").into_any_element()]
        } else if let Some(summary) = scan {
            let mut rows: Vec<_> = vec![
                div()
                    .flex()
                    .flex_row()
                    .gap_2()
                    .child(fingerprint_stat_card("Files Scanned", summary.files_scanned, theme).into_any_element())
                    .child(fingerprint_stat_card("Findings", summary.findings.len(), theme).into_any_element())
                    .child(fingerprint_stat_card("Source Maps", summary.source_maps_found, theme).into_any_element())
                    .into_any_element(),
            ];
            if summary.findings.is_empty() {
                rows.push(div().p_3().rounded(px(6.0)).bg(theme.bg_card).text_xs().text_color(theme.text_muted).child("No leaked secrets found in bundle output.").into_any_element());
            } else {
                for f in summary.findings.iter().take(100) {
                    let sev_color = match f.severity.as_str() {
                        "Critical" => rgb(0xb91c1cu32),
                        "High" => rgb(0xef4444u32),
                        "Medium" => rgb(0xf97316u32),
                        _ => rgb(0xeab308u32),
                    };
                    rows.push(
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
                                    .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(theme.text_primary).child(f.kind.clone()))
                                    .child(div().text_xs().text_color(theme.text_muted).child(format!("{}:{}:{}", f.file, f.line, f.column))),
                            )
                            .child(div().text_xs().text_color(theme.text_muted).child(f.redacted.clone()))
                            .children((!f.bounty_hint.is_empty()).then(|| {
                                div().text_xs().text_color(theme.text_subtle).child(f.bounty_hint.clone()).into_any_element()
                            }))
                            .into_any_element(),
                    );
                }
            }
            rows
        } else {
            vec![div().p_3().rounded(px(6.0)).bg(theme.bg_card).text_xs().text_color(theme.text_muted).child("No scan yet. Press \"Scan Workspace\" to check shipped bundle output for leaked secrets.").into_any_element()]
        })
}

