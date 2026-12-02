use crate::app_state::{FocusedPanel, HadesNativeState};
use crate::editor::vsx::manifest::ExtensionManifest;
use crate::theme::Theme;
use crate::ui::icons::{icon_12, icon_14, IconName};
use crate::HadesAppView;
use gpui_kit::gpui::*;

pub fn format_downloads(count: u64) -> String {
    if count >= 1_000_000 {
        format!("{:.1}M", count as f64 / 1_000_000.0)
    } else if count >= 1_000 {
        format!("{:.0}k", count as f64 / 1_000.0)
    } else {
        count.to_string()
    }
}

pub fn format_rating(rating: f64) -> String {
    if rating <= 0.0 {
        "—".to_string()
    } else {
        format!("{rating:.1}")
    }
}

pub fn render_extensions_panel(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;

    let mcp_servers = &state.mcp_store.installed_servers;
    // Workflows are workspace markdown; skills are the catalog injected into the prompt.
    let workflows = state.workspace_workflows();
    let skills = ::engine::domain::extensions::hermes_skills::catalog();

    let installed_count = state.vsx.installed.len() + crate::panels::openvsx::installed_count();
    let mcp_count = mcp_servers.len();
    let workflow_count = workflows.len();
    let skills_count = skills.len();

    let categories = [
        "Browse".to_string(),
        format!("Installed ({installed_count})"),
        format!("MCP Servers ({mcp_count})"),
        format!("Workflows ({workflow_count})"),
        format!("Agent Skills ({skills_count})"),
        format!(".rs-vsix ({})", state.lang.ext_host.entries().len()),
    ];

    let active_cat = state.extensions_category;
    let query = &state.vsx.search_query;
    let search_focused = state.layout.focused == FocusedPanel::Explorer;

    div()
        .flex()
        .flex_col()
        .size_full()
        .min_w_0()
        .bg(theme.bg_sidebar)
        .child(
            div()
                .flex()
                .flex_col()
                .flex_shrink_0()
                .p_2()
                .gap_2()
                .border_b_1()
                .border_color(theme.border_subtle)
                .child(
                    div().flex().items_center().gap_2()
                        .child(icon_14(IconName::Blocks, theme.accent))
                        .child(div().text_sm().font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_primary).child("Extensions")),
                )
                .child(
                    div().flex().items_center().min_w_0().gap_1().h(px(29.0))
                        .px_1p5().rounded(px(5.0)).border_1()
                        .border_color(if search_focused { theme.border_focus } else { theme.border_subtle })
                        .bg(theme.bg_input)
                        .child(
                            div().flex_1().min_w_0().truncate().text_xs().cursor_text()
                                .text_color(if query.is_empty() { theme.text_muted } else { theme.text_primary })
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                                    this.state.layout.focused = FocusedPanel::Explorer;
                                    window.focus(&this.focus_handle, cx);
                                    cx.notify();
                                }))
                                .child(if query.is_empty() { "Search Open VSX".to_owned() } else { query.clone() }),
                        )
                        .children((!query.is_empty()).then(|| {
                            div().flex_shrink_0().p_1().cursor_pointer()
                                .child(icon_12(IconName::X, theme.text_muted))
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                    this.state.vsx.search_query.clear();
                                    crate::panels::openvsx::clear_search();
                                    cx.notify();
                                }))
                        }))
                        .child(
                            div().id("openvsx-search").flex_shrink_0().p_1().rounded(px(4.0))
                                .cursor_pointer().hover(|s| s.bg(theme.bg_hover))
                                .tooltip(|window, cx| gpui_kit::component::tooltip::Tooltip::new("Search Open VSX").build(window, cx))
                                .child(icon_12(IconName::Search, theme.accent))
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                                    this.search_openvsx(window, cx);
                                })),
                        ),
                ),
        )
        // Category Pills (Marketplace, Installed, MCP, Skills) with dynamic counts
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_1p5()
                .px_3()
                .py_2()
                .border_b_1()
                .border_color(theme.border_subtle)
                .flex_wrap()
                .children(categories.into_iter().enumerate().map(|(idx, title)| {
                    let is_sel = idx == active_cat;
                    div()
                        .px_2()
                        .py_0p5()
                        .rounded_full()
                        .cursor_pointer()
                        .bg(if is_sel {
                            theme.accent
                        } else {
                            theme.bg_raised
                        })
                        .border_1()
                        .border_color(if is_sel {
                            theme.accent
                        } else {
                            theme.border_subtle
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
                        .hover(|s| s.text_color(theme.text_primary))
                        .child(title)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _e, _w, cx| {
                                this.state.extensions_category = idx;
                                cx.notify();
                            }),
                        )
                })),
        )
        // Scrollable Content Area based on Category
        .child(
            div()
                .id("extensions_list_scroll")
                .min_h_0()
                .flex()
                .flex_col()
                .flex_1()
                .overflow_y_scroll()
                .p_2()
                .gap_2()
                .child(match active_cat {
                    0 => crate::panels::openvsx::render_marketplace(state, cx).into_any_element(),
                    1 => div().flex().flex_col().gap_2()
                        .child(crate::panels::openvsx::render_installed(state, cx))
                        .children((!state.vsx.installed.is_empty()).then(|| render_installed_category(state, theme, cx)))
                        .into_any_element(),
                    2 => render_mcp_category(mcp_servers, theme).into_any_element(),
                    3 => render_hermes_category(&workflows, state.workflow_runs(), theme, cx).into_any_element(),
                    4 => render_skills_category(&skills, theme).into_any_element(),
                    5 => super::extensions_native::render_native_category(state, theme, cx).into_any_element(),
                    _ => div().into_any_element(),
                }),
        )
}

fn render_installed_category(
    state: &HadesNativeState,
    theme: &Theme,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let installed = &state.vsx.installed;

    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .px_1()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_1p5()
                        .child(icon_12(IconName::Check, theme.status_green))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.status_green)
                                .child("INSTALLED .VSIX EXTENSIONS")
                        )
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_subtle)
                        .child(format!("{} active", installed.len()))
                )
        )
        // If no extensions installed yet, show friendly empty state
        .child(if installed.is_empty() {
            div()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .p_6()
                .gap_2()
                .bg(theme.bg_card)
                .rounded(px(6.0))
                .border_1()
                .border_color(theme.border_subtle)
                .child(icon_14(IconName::Package, theme.text_subtle))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.text_primary)
                        .child("No Extensions Installed Yet")
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_muted)
                        .text_center()
                        .child("Browse the Open VSX marketplace to install themes, snippets, and language extensions.")
                )
                .child(
                    div()
                        .px_3()
                        .py_1()
                        .rounded(px(4.0))
                        .bg(theme.accent)
                        .text_xs()
                        .text_color(theme.text_primary)
                        .cursor_pointer()
                        .hover(|s| s.opacity(0.85))
                        .child("Browse Marketplace")
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _e, _w, cx| {
                            this.state.extensions_category = 0;
                            cx.notify();
                        }))
                )
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .gap_2()
                .children(installed.iter().map(|manifest| {
                    render_installed_card(manifest, theme, cx)
                }))
                .into_any_element()
        })
}

fn render_installed_card(
    manifest: &ExtensionManifest,
    theme: &Theme,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let id = manifest.id();
    let display_title = manifest.display_title().to_string();
    let desc = manifest
        .description
        .clone()
        .unwrap_or_else(|| "No description provided.".to_string());

    let (theme_count, snippet_count, lang_count, cmd_count) =
        if let Some(contribs) = &manifest.contributes {
            (
                contribs.themes.len(),
                contribs.snippets.len(),
                contribs.languages.len(),
                contribs.commands.len(),
            )
        } else {
            (0, 0, 0, 0)
        };

    div()
        .flex()
        .flex_col()
        .p_2p5()
        .rounded(px(5.0))
        .bg(theme.bg_card)
        .border_1()
        .border_color(theme.border_subtle)
        .gap_1p5()
        .hover(|s| s.border_color(theme.border_focus))
        // Top row
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_1p5()
                        .child(icon_14(IconName::Package, theme.status_green))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_primary)
                                .child(display_title),
                        )
                        .child(
                            div()
                                .px_1p5()
                                .py_0p5()
                                .rounded(px(3.0))
                                .bg(theme.bg_raised)
                                .text_xs()
                                .text_color(theme.text_subtle)
                                .child(manifest.publisher.clone()),
                        ),
                )
                .child(
                    div()
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(3.0))
                        .bg(theme.bg_raised)
                        .text_xs()
                        .text_color(theme.text_muted)
                        .child(format!("v{}", manifest.version)),
                ),
        )
        // Description
        .child(div().text_xs().text_color(theme.text_muted).child(desc))
        // Contributes badges row
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .flex_wrap()
                .gap_1p5()
                .children((theme_count > 0).then(|| {
                    div()
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(3.0))
                        .bg(theme.bg_raised)
                        .text_xs()
                        .text_color(theme.accent)
                        .child(format!("{theme_count} theme(s)"))
                }))
                .children((snippet_count > 0).then(|| {
                    div()
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(3.0))
                        .bg(theme.bg_raised)
                        .text_xs()
                        .text_color(theme.status_yellow)
                        .child(format!("{snippet_count} snippet(s)"))
                }))
                .children((lang_count > 0).then(|| {
                    div()
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(3.0))
                        .bg(theme.bg_raised)
                        .text_xs()
                        .text_color(theme.status_green)
                        .child(format!("{lang_count} lang(s)"))
                }))
                .children((cmd_count > 0).then(|| {
                    div()
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(3.0))
                        .bg(theme.bg_raised)
                        .text_xs()
                        .text_color(theme.text_muted)
                        .child(format!("{cmd_count} cmd(s)"))
                })),
        )
        // Bottom row: Path preview & Uninstall button
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .pt_1()
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_subtle)
                        .child(id.clone()),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_1()
                        .px_2()
                        .py_0p5()
                        .rounded(px(3.0))
                        .bg(theme.bg_raised)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .text_xs()
                        .text_color(theme.status_red)
                        .cursor_pointer()
                        .hover(|s| {
                            s.bg(theme.status_red)
                                .text_color(theme.text_primary)
                                .border_color(theme.status_red)
                        })
                        .child(icon_12(IconName::Trash, theme.status_red))
                        .child("Uninstall")
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener({
                                let ext_id = id.clone();
                                move |this, _e, _w, cx| {
                                    match this.state.uninstall_legacy_extension(&ext_id) {
                                        Ok(()) => {
                                            this.state
                                                .toast_manager
                                                .push_success(&format!("Uninstalled {}", ext_id));
                                        }
                                        Err(e) => {
                                            this.state
                                                .toast_manager
                                                .push_error(&format!("Uninstall failed: {e}"));
                                        }
                                    }
                                    cx.notify();
                                }
                            }),
                        ),
                ),
        )
}

/// Category 2: MCP Protocol Servers
fn render_mcp_category(
    mcp_servers: &[crate::panels::McpServerConfig],
    theme: &Theme,
) -> impl IntoElement {
    let is_empty = mcp_servers.is_empty();
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_1p5()
                .px_1()
                .child(icon_12(IconName::Server, theme.accent))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.accent)
                        .child("CONFIGURED MCP SERVERS"),
                ),
        )
        .children(
            mcp_servers
                .iter()
                .map(|server| {
                    let name = server.name.clone();
                    let enabled = server.enabled;
                    let type_ = server.type_.clone();
                    let cmd_line = format!("{} {}", server.command, server.args.join(" "));
                    div()
                        .flex()
                        .flex_col()
                        .p_2()
                        .rounded(px(4.0))
                        .bg(theme.bg_card)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .gap_1()
                        .hover(|s| s.border_color(theme.border_focus))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1p5()
                                        .child(icon_12(IconName::Package, theme.accent))
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(theme.text_primary)
                                                .child(name),
                                        ),
                                )
                                .child(
                                    div()
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded(px(3.0))
                                        .bg(theme.bg_raised)
                                        .text_xs()
                                        .text_color(if enabled {
                                            theme.status_green
                                        } else {
                                            theme.text_subtle
                                        })
                                        .child(if enabled { "Enabled" } else { "Disabled" }),
                                ),
                        )
                        .child(div().text_xs().text_color(theme.text_muted).child(cmd_line))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .text_xs()
                                .text_color(theme.text_subtle)
                                .child(type_),
                        )
                }),
        )
        .children(is_empty.then(|| {
            div()
                .p_4()
                .text_xs()
                .text_color(theme.text_muted)
                .child("No MCP servers configured. Add servers from the MCP Store.")
        }))
}

/// Category 4: the real skill catalog — every `SKILL.md` the agent can load by
/// name, grouped by where it came from. This is what `build_skills_catalog_for_prompt`
/// puts in front of the model, so seeing it here is how a user finds out a skill
/// is or is not reachable.
fn render_skills_category(
    skills: &[::engine::domain::extensions::hermes_skills::IntegratedSkill],
    theme: &Theme,
) -> impl IntoElement {
    use std::collections::BTreeMap;
    let mut by_source: BTreeMap<&str, Vec<_>> = BTreeMap::new();
    for s in skills {
        by_source.entry(s.source.as_str()).or_default().push(s);
    }
    let is_empty = skills.is_empty();

    div()
        .flex()
        .flex_col()
        .gap_2()
        .children(by_source.into_iter().map(|(source, items)| {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_1p5()
                        .px_1()
                        .child(icon_12(IconName::Sparkles, theme.status_yellow))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.status_yellow)
                                .child(format!("{} ({})", source.to_uppercase(), items.len())),
                        ),
                )
                .children(items.into_iter().map(|s| {
                    div()
                        .flex()
                        .flex_col()
                        .p_2()
                        .rounded(px(4.0))
                        .bg(theme.bg_card)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .gap_1()
                        .hover(|st| st.border_color(theme.border_focus))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text_primary)
                                .child(s.name.clone()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.text_muted)
                                .child(if s.description.is_empty() {
                                    // No description means the model gets a
                                    // name with no hint of when to use it.
                                    "No description — add one to its frontmatter".to_string()
                                } else {
                                    s.description.clone()
                                }),
                        )
                }))
        }))
        .children(is_empty.then(|| {
            div()
                .p_4()
                .text_xs()
                .text_color(theme.text_muted)
                .child("No skills found. Bundled skills live in bundles/hermes-skills/skills; \
                        per-workspace ones in .claude/skills or .agent/skills.")
        }))
}

/// Category 3: workspace workflow markdown (not skills — see above).
fn render_hermes_category(
    hermes_skills: &[(String, String, usize)],
    recent_runs: Vec<::engine::domain::services::workflow::Run>,
    theme: &Theme,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let is_empty = hermes_skills.is_empty();
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_1p5()
                .px_1()
                .child(icon_12(IconName::Brain, theme.status_yellow))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.status_yellow)
                        .child("HERMES AGENT SKILLS"),
                ),
        )
        .children(
            hermes_skills
                .iter()
                .map(|(name, desc, steps)| {
                    div()
                        .flex()
                        .flex_col()
                        .p_2()
                        .rounded(px(4.0))
                        .bg(theme.bg_card)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .gap_1()
                        .hover(|s| s.border_color(theme.border_focus))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap_1p5()
                                        .child(icon_12(IconName::Sparkles, theme.status_yellow))
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(theme.text_primary)
                                                .child(name.clone()),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap_1()
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded(px(3.0))
                                        .bg(theme.bg_raised)
                                        .text_xs()
                                        .text_color(theme.status_green)
                                        .child(icon_12(IconName::Check, theme.status_green))
                                        .child(format!("{steps} steps")),
                                ),
                        )
                        .child(div().text_xs().text_color(theme.text_muted).child(desc.clone()))
                        // Listed-but-unrunnable was the gap: these files were
                        // discovered and counted, and nothing ever executed one.
                        .child({
                            let wf = name.clone();
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_1()
                                .mt_1()
                                .px_2()
                                .py_0p5()
                                .rounded(px(3.0))
                                .cursor_pointer()
                                .bg(theme.bg_raised)
                                .border_1()
                                .border_color(theme.border_subtle)
                                .hover(|s| s.bg(theme.bg_hover))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _e, _w, cx| {
                                        this.state.run_workflow(&wf);
                                        cx.notify();
                                    }),
                                )
                                .child(icon_12(IconName::Play, theme.accent))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.text_primary)
                                        .child("Run"),
                                )
                        })
                }),
        )
        // What previous runs did, so a workflow is not a black box.
        .children({
            let runs = recent_runs;
            (!runs.is_empty()).then(|| {
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .mt_2()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme.text_subtle)
                            .child("RECENT RUNS"),
                    )
                    .children(runs.into_iter().take(8).map(|r| {
                        let (done, total) = r.progress();
                        let failed = r.failed();
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .px_2()
                            .py_1()
                            .rounded(px(3.0))
                            .bg(theme.bg_card)
                            .border_l_2()
                            .border_color(if failed { theme.status_red } else { theme.status_green })
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.text_primary)
                                    .child(r.workflow.clone()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.text_subtle)
                                    .child(format!(
                                        "{done}/{total} steps{}",
                                        if failed { " · failed" } else { "" }
                                    )),
                            )
                    }))
            })
        })
        .children(is_empty.then(|| {
            div()
                .p_4()
                .text_xs()
                .text_color(theme.text_muted)
                .child("No workflows discovered. Add markdown workflows under .agents/workflows.")
        }))
}

pub struct ExtensionsPanel;

impl crate::panels::traits::WorkbenchPanel for ExtensionsPanel {
    fn id(&self) -> &'static str {
        "extensions"
    }

    fn title(&self) -> &'static str {
        "EXTENSIONS & MCP"
    }

    fn icon(&self) -> IconName {
        IconName::Blocks
    }

    fn render(&self, state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> AnyElement {
        render_extensions_panel(state, cx).into_any_element()
    }
}


