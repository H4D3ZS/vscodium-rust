use super::*;

pub(super) fn sentinel_inspector(
    scan_report: Option<::engine::domain::mobhunt::models::ScanReport>,
    selected_idx: Option<usize>,
    active_poc: Option<::engine::domain::mobhunt::validation::poc_generator::ExploitPoc>,
    active_h1: Option<String>,
    target_pkg: Option<String>,
    theme: &Th,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    if let (Some(report), Some(idx)) = (scan_report.as_ref(), selected_idx) {
        if let Some(f) = report.findings.get(idx) {
            div()
                .flex()
                .flex_col()
                .p_2p5()
                .rounded(px(6.0))
                .bg(theme.bg_card)
                .border_1()
                .border_color(theme.accent)
                .gap_2()
                .child(inspector_actions(f, report, &target_pkg, theme, cx))
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_muted)
                        .child(f.description.clone()),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .p_2()
                        .rounded(px(4.0))
                        .bg(rgb(0x0e131f))
                        .border_1()
                        .border_color(rgb(0x1a2438))
                        .child(
                            div()
                                .font_family("Cascadia Code, Consolas, monospace")
                                .text_xs()
                                .text_color(rgb(0xa5b4fc))
                                .child(if f.snippet.is_empty() {
                                    "No source snippet available".to_string()
                                } else {
                                    f.snippet.clone()
                                }),
                        ),
                )
                .child(inspector_poc(active_poc, theme))
                .child(inspector_h1(active_h1, theme))
                .into_any_element()
        } else {
            div().into_any_element()
        }
    } else {
        div().into_any_element()
    }
}

pub(super) fn inspector_actions(
    f: &::engine::domain::mobhunt::models::Finding,
    report: &::engine::domain::mobhunt::models::ScanReport,
    target_pkg: &Option<String>,
    theme: &Th,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(theme.accent)
                .child(format!("Finding Detail: {}", f.title)),
        )
        .child(inspector_buttons(f, report, target_pkg, theme, cx))
}

pub(super) fn inspector_h1(active_h1: Option<String>, theme: &Th) -> impl IntoElement {
    if let Some(ref h1) = active_h1 {
        div()
            .flex()
            .flex_col()
            .p_2()
            .rounded(px(4.0))
            .bg(rgb(0x181e2b))
            .border_1()
            .border_color(theme.accent)
            .gap_1()
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme.accent)
                    .child("Generated HackerOne Markdown"),
            )
            .child(
                div()
                    .p_1p5()
                    .rounded(px(3.0))
                    .bg(rgb(0x0b0e14))
                    .font_family("Cascadia Code, Consolas, monospace")
                    .text_xs()
                    .text_color(rgb(0xe2e8f0))
                    .child(h1.lines().take(12).collect::<Vec<_>>().join("\n")),
            )
            .into_any_element()
    } else {
        div().into_any_element()
    }
}

pub(super) fn inspector_poc(
    active_poc: Option<::engine::domain::mobhunt::validation::poc_generator::ExploitPoc>,
    theme: &Th,
) -> impl IntoElement {
    if let Some(ref poc) = active_poc {
        div()
            .flex()
            .flex_col()
            .p_2()
            .rounded(px(4.0))
            .bg(rgb(0x131f1a))
            .border_1()
            .border_color(theme.status_green)
            .gap_1()
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme.status_green)
                    .child(poc.title.clone()),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme.text_muted)
                    .child(poc.execution_instructions.clone()),
            )
            .child(
                div()
                    .p_1p5()
                    .rounded(px(3.0))
                    .bg(rgb(0x0a110e))
                    .font_family("Cascadia Code, Consolas, monospace")
                    .text_xs()
                    .text_color(rgb(0x86efac))
                    .child(poc.payload_or_command.clone()),
            )
            .into_any_element()
    } else {
        div().into_any_element()
    }
}

pub(super) fn inspector_buttons(
    f: &::engine::domain::mobhunt::models::Finding,
    report: &::engine::domain::mobhunt::models::ScanReport,
    target_pkg: &Option<String>,
    theme: &Th,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let finding_clone = f.clone();
    let finding_clone_for_h1 = f.clone();
    let target_app_clone = report.target_app.clone();
    let target_pkg_str = target_pkg
        .clone()
        .unwrap_or_else(|| report.target_app.identifier.clone());
    div()
                                        .flex()
                                        .flex_row()
                                        .gap_1p5()
                                        .child(
                                            div()
                                                .px_2()
                                                .py_0p5()
                                                .rounded(px(3.0))
                                                .cursor_pointer()
                                                .bg(theme.accent)
                                                .hover(|s| s.bg(theme.accent_hover))
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(rgb(0xffffff))
                                                .on_mouse_down(MouseButton::Left, cx.listener(move |_this, _event, _window, cx| {
                                                    let poc = ::engine::domain::mobhunt::MobHuntEngine::generate_poc(&finding_clone, Some(&target_pkg_str));
                                                    if let Ok(mut a) = get_apex_state().lock() {
                                                        if let Some(ref p) = poc {
                                                            a.jb_console.push(format!("[poc] ✓ Synthesized {}: {}", p.title, p.payload_or_command));
                                                        }
                                                        a.active_generated_poc = poc;
                                                    }
                                                    cx.notify();
                                                }))
                                                .child("⚡ Synthesize PoC"),
                                        )
                                        .child(
                                            div()
                                                .px_2()
                                                .py_0p5()
                                                .rounded(px(3.0))
                                                .cursor_pointer()
                                                .bg(theme.bg_raised)
                                                .border_1()
                                                .border_color(theme.border_subtle)
                                                .hover(|s| s.bg(theme.bg_hover))
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(theme.text_primary)
                                                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _event, _window, cx| {
                                                    let h1 = ::engine::domain::mobhunt::MobHuntEngine::generate_h1_report(&finding_clone_for_h1, Some(&target_app_clone));
                                                    let slug: String = finding_clone_for_h1
                                                        .rule_id
                                                        .chars()
                                                        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
                                                        .collect::<String>()
                                                        .trim_matches('-')
                                                        .to_string();
                                                    let slug = if slug.is_empty() { "finding".to_string() } else { slug };
                                                    if !this.state.workspace.is_open {
                                                        if let Ok(mut a) = get_apex_state().lock() {
                                                            a.jb_console.push("[h1] Open a folder first: the report is written to <workspace>/reports/".to_string());
                                                        }
                                                        return;
                                                    }
                                                    let dir = this.state.workspace.root.join("reports");
                                                    if let Err(e) = std::fs::create_dir_all(&dir) {
                                                        if let Ok(mut a) = get_apex_state().lock() {
                                                            a.jb_console.push(format!("[h1] cannot create reports/: {e}"));
                                                        }
                                                        return;
                                                    }
                                                    let path = dir.join(format!("h1-{slug}.md"));
                                                    match std::fs::write(&path, &h1) {
                                                        Ok(()) => {
                                                            if let Ok(mut a) = get_apex_state().lock() {
                                                                a.jb_console.push(format!("[h1] ✓ Wrote {}", path.display()));
                                                                a.active_h1_report = Some(h1);
                                                            }
                                                        }
                                                        Err(e) => {
                                                            if let Ok(mut a) = get_apex_state().lock() {
                                                                a.jb_console.push(format!("[h1] write failed: {e}"));
                                                            }
                                                        }
                                                    }
                                                    cx.notify();
                                                }))
                                                .child("Save H1 Report"),
                                        )
}
