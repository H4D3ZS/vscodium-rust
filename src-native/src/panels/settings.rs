// Preferences & Runtime Settings Panel for Native GPUI.
//
// 100% Parity with TypeScript SettingsPage.tsx & registry.ts:
// - 8 Canonical Sections:
//   1. Editor (Editor, Workspace)
//   2. Appearance (Theme)
//   3. AI Models (Models & API Keys, Model Selection, Lemonade, Free Claude Code, Inference Backend)
//   4. Agent (Chat & Agent, Permissions, Skill Store, Specs & Workflow)
//   5. Additional Modules (Module Installer, Platform Status)
//   6. Privacy & Account (Account, Enterprise, Privacy)
//   7. Keyboard (Keyboard Shortcuts)
//   8. Advanced (APEX, Vector Index, Kortex, Memory, Steering, Hooks, LSP, MCP, PyTorch)

use crate::app_state::HadesNativeState;
use crate::ui::icons::{ui_icon, IconName};
use crate::HadesAppView;
use gpui_kit::gpui::*;

#[allow(dead_code)]
pub struct SettingsSectionDef {
    pub id: &'static str,
    pub label: &'static str,
    pub icon: IconName,
    pub items: &'static [&'static str],
}

pub const SETTINGS_SECTIONS: &[SettingsSectionDef] = &[
    SettingsSectionDef {
        id: "editor",
        label: "Editor",
        icon: IconName::FileCode,
        items: &["Editor", "Workspace"],
    },
    SettingsSectionDef {
        id: "appearance",
        label: "Appearance",
        icon: IconName::Palette,
        items: &["Theme"],
    },
    SettingsSectionDef {
        id: "ai-models",
        label: "AI Models",
        icon: IconName::Brain,
        items: &[
            "Models & API Keys",
            "Model Selection",
            "Lemonade",
            "Free Claude Code",
            "Inference Backend",
            "Local AI",
        ],
    },
    SettingsSectionDef {
        id: "agent",
        label: "Agent",
        icon: IconName::Bot,
        items: &[
            "Chat & Agent",
            "Permissions",
            "Skill Store",
            "Specs & Workflow",
        ],
    },
    SettingsSectionDef {
        id: "extensions",
        label: "Additional Modules",
        icon: IconName::Blocks,
        items: &["Module Installer", "Platform Status"],
    },
    SettingsSectionDef {
        id: "privacy-account",
        label: "Privacy & Account",
        icon: IconName::User,
        items: &["Account", "Enterprise", "Privacy"],
    },
    SettingsSectionDef {
        id: "keyboard",
        label: "Keyboard",
        icon: IconName::Keyboard,
        items: &["Keyboard Shortcuts"],
    },
    SettingsSectionDef {
        id: "advanced",
        label: "Advanced",
        icon: IconName::Cpu,
        items: &[
            "APEX Intelligence",
            "Vector Index",
            "Kortex / AIM",
            "Memory (.aim)",
            "Steering & Rules",
            "Hooks & Lifecycle",
            "Language Servers",
            "MCP & Tools",
            "PyTorch ML Studio",
        ],
    },
];

pub fn render_settings_panel(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    render_settings_page_view(state, cx)
}

pub fn render_settings_page_view(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> AnyElement {
    let theme = &state.theme;
    let active_sec_idx = state
        .settings.category
        .min(SETTINGS_SECTIONS.len().saturating_sub(1));
    let active_sec = &SETTINGS_SECTIONS[active_sec_idx];
    let active_item_idx = state
        .settings.item
        .min(active_sec.items.len().saturating_sub(1));
    let search_query = state.settings.search.to_lowercase();

    // Real runtime signal for the header chip: the active local inference backend
    // and its live probe status, not a static renderer/perf claim.
    let inf_connected =
        state.inference_health.status == crate::ui::InferenceStatus::Connected;
    let inf_badge = format!(
        "{} · {}",
        state.inference_health.backend,
        state.inference_health.status.label()
    );
    let inf_badge_color = if inf_connected {
        theme.status_green
    } else {
        theme.text_subtle
    };
    let inf_badge_bg = if inf_connected {
        rgba(0x22c55e18)
    } else {
        theme.bg_raised
    };
    let inf_badge_border = if inf_connected {
        rgba(0x22c55e30)
    } else {
        theme.border_subtle
    };

    div()
        .id("settings_page_root")
        .flex()
        .flex_col()
        .size_full()
        .bg(theme.bg_editor)
        .overflow_hidden()
        // ── 1. Top Header Bar (Matching SettingsPage.tsx) ──
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .px_7()
                .py_3()
                .bg(theme.bg_editor)
                .border_b_1()
                .border_color(theme.border_subtle)
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_4()
                        .flex_1()
                        .child(
                            div()
                                .text_lg()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_primary)
                                .child("Settings"),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .px_3()
                                .h(px(28.0))
                                .w_full()
                                .max_w(px(480.0))
                                .rounded(px(6.0))
                                .bg(rgba(0xffffff0d))
                                .border_1()
                                .border_color(rgba(0xffffff1a))
                                .child(ui_icon(IconName::Search, 13.0, theme.text_subtle))
                                .child(
                                    div()
                                        .flex_1()
                                        .text_xs()
                                        .text_color(if state.settings.search.is_empty() {
                                            theme.text_subtle
                                        } else {
                                            theme.text_primary
                                        })
                                        .child(if state.settings.search.is_empty() {
                                            "Search settings...".to_string()
                                        } else {
                                            state.settings.search.clone()
                                        }),
                                )
                                .children((!state.settings.search.is_empty()).then(|| {
                                    div()
                                        .cursor_pointer()
                                        .hover(|s| s.text_color(theme.text_primary))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _event, _window, cx| {
                                                this.state.settings.search.clear();
                                                cx.notify();
                                            }),
                                        )
                                        .child(ui_icon(IconName::X, 12.0, theme.text_subtle))
                                })),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .px_2p5()
                        .py_0p5()
                        .rounded(px(4.0))
                        .bg(inf_badge_bg)
                        .border_1()
                        .border_color(inf_badge_border)
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(inf_badge_color)
                        .child(ui_icon(IconName::Cpu, 11.0, inf_badge_color))
                        .child(inf_badge),
                )
                // Settings portability: one JSON bundle you move yourself.
                // Credentials are excluded when it is built, not scrubbed after.
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_1p5()
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_1()
                                .px_2()
                                .py_1()
                                .rounded(px(5.0))
                                .bg(theme.bg_raised)
                                .border_1()
                                .border_color(theme.border_subtle)
                                .cursor_pointer()
                                .hover(|st| st.bg(theme.bg_hover))
                                .text_xs()
                                .text_color(theme.text_primary)
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _e, _w, cx| {
                                        this.state.export_settings_bundle();
                                        cx.notify();
                                    }),
                                )
                                .child(ui_icon(IconName::Download, 11.0, theme.text_subtle))
                                .child("Export"),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_1()
                                .px_2()
                                .py_1()
                                .rounded(px(5.0))
                                .bg(theme.bg_raised)
                                .border_1()
                                .border_color(theme.border_subtle)
                                .cursor_pointer()
                                .hover(|st| st.bg(theme.bg_hover))
                                .text_xs()
                                .text_color(theme.text_primary)
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _e, _w, cx| {
                                        this.state.import_settings_bundle();
                                        cx.notify();
                                    }),
                                )
                                .child(ui_icon(IconName::Package, 11.0, theme.text_subtle))
                                .child("Import"),
                        ),
                ),
        )
        // ── 2. Settings Body (2-Column: Sidebar + Content Pane) ──
        .child(
            div()
                .flex()
                .flex_row()
                .flex_1()
                .overflow_hidden()
                // ── Left Vertical Navigation (220px) ──
                .child(
                    div()
                        .w(px(220.0))
                        .h_full()
                        .bg(theme.bg_sidebar)
                        .border_r_1()
                        .border_color(theme.border_subtle)
                        .id("settings_sidebar_scroll")
                        .flex()
                        .flex_col()
                        .overflow_y_scroll()
                        .children(SETTINGS_SECTIONS.iter().enumerate().map(|(idx, sec)| {
                            let is_current = idx == active_sec_idx;
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_2p5()
                                .px_4()
                                .h(px(32.0))
                                .cursor_pointer()
                                .border_l_2()
                                .border_color(if is_current {
                                    theme.accent
                                } else {
                                    rgba(0x00000000)
                                })
                                .bg(if is_current {
                                    rgba(0x4f8ef71f)
                                } else {
                                    rgba(0x00000000)
                                })
                                .hover(|s| {
                                    s.bg(if is_current {
                                        rgba(0x4f8ef72e)
                                    } else {
                                        rgba(0xffffff0a)
                                    })
                                })
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _e, _w, cx| {
                                        this.state.settings.category = idx;
                                        this.state.settings.item = 0;
                                        cx.notify();
                                    }),
                                )
                                .child(ui_icon(
                                    sec.icon,
                                    14.0,
                                    if is_current {
                                        theme.accent
                                    } else {
                                        theme.text_subtle
                                    },
                                ))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(if is_current {
                                            FontWeight::MEDIUM
                                        } else {
                                            FontWeight::NORMAL
                                        })
                                        .text_color(if is_current {
                                            rgb(0xffffff)
                                        } else {
                                            theme.text_muted
                                        })
                                        .child(sec.label),
                                )
                        })),
                )
                // ── Right Main Content Pane ──
                .child(
                    div()
                        .id("settings_content_scroll")
                        .flex_1()
                        .h_full()
                        .overflow_y_scroll()
                        .px_8()
                        .py_6()
                        .flex()
                        .flex_col()
                        .gap_4()
                        .max_w(px(920.0))
                        // Sub-nav chips
                        .children((active_sec.items.len() > 1).then(|| {
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .flex_wrap()
                                .gap_1p5()
                                .pb_3()
                                .border_b_1()
                                .border_color(rgba(0xffffff0f))
                                .mb_2()
                                .children(active_sec.items.iter().enumerate().map(
                                    |(item_idx, item_name)| {
                                        let is_active = item_idx == active_item_idx;
                                        div()
                                            .px_3()
                                            .py_1()
                                            .rounded(px(3.0))
                                            .cursor_pointer()
                                            .bg(if is_active {
                                                rgb(0x007acc)
                                            } else {
                                                rgba(0x00000000)
                                            })
                                            .border_1()
                                            .border_color(if is_active {
                                                rgb(0x007acc)
                                            } else {
                                                rgba(0xffffff1f)
                                            })
                                            .text_xs()
                                            .font_weight(if is_active {
                                                FontWeight::BOLD
                                            } else {
                                                FontWeight::NORMAL
                                            })
                                            .text_color(if is_active {
                                                rgb(0xffffff)
                                            } else {
                                                theme.text_muted
                                            })
                                            .hover(|s| {
                                                s.bg(if is_active {
                                                    rgb(0x007acc)
                                                } else {
                                                    rgba(0xffffff0d)
                                                })
                                            })
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(move |this, _e, _w, cx| {
                                                    this.state.settings.item = item_idx;
                                                    cx.notify();
                                                }),
                                            )
                                            .child(*item_name)
                                    },
                                ))
                        }))
                        // Panel body content
                        .child(match active_sec_idx {
                            0 => render_editor_section(state, active_item_idx, &search_query, cx),
                            1 => {
                                render_appearance_section(state, active_item_idx, &search_query, cx)
                            }
                            2 => {
                                render_ai_models_section(state, active_item_idx, &search_query, cx)
                            }
                            3 => render_agent_section(state, active_item_idx, &search_query, cx),
                            4 => {
                                render_extensions_section(state, active_item_idx, &search_query, cx)
                            }
                            5 => render_privacy_account_section(
                                state,
                                active_item_idx,
                                &search_query,
                                cx,
                            ),
                            6 => render_keyboard_section(state, active_item_idx, &search_query, cx),
                            7 => render_advanced_section(state, active_item_idx, &search_query, cx),
                            _ => div().child("Select a section").into_any_element(),
                        }),
                ),
        )
        .into_any_element()
}

// ─────────────────────────────────────────────────────────────────────────────
// 1. EDITOR SECTION (Editor, Workspace)
// ─────────────────────────────────────────────────────────────────────────────
fn render_editor_section(
    state: &HadesNativeState,
    item_idx: usize,
    _query: &str,
    cx: &mut Context<HadesAppView>,
) -> AnyElement {
    let theme = &state.theme;
    let word_wrap_active = state
        .active_tab()
        .map(|t| t.model.wrap.enabled)
        .unwrap_or(true);

    if item_idx == 1 {
        // Workspace
        return div()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme.text_primary)
                            .child("WORKSPACE"),
                    )
                    .child(div().text_xs().text_color(theme.text_muted).mt_0p5().child(
                        "Configure workspace directories, auto-save interval, and trust settings.",
                    )),
            )
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme.text_subtle)
                    .child("FILES & PERSISTENCE"),
            )
            .child(render_clean_row(
                "Workspace Root Folder",
                "Root directory currently loaded in the project file explorer.",
                div()
                    .px_2p5()
                    .py_1()
                    .rounded(px(4.0))
                    .bg(rgba(0xffffff0f))
                    .border_1()
                    .border_color(rgba(0xffffff1a))
                    .text_xs()
                    .text_color(theme.text_primary)
                    .child(state.workspace.root.to_string_lossy().to_string()),
                theme,
            ))
            .child(render_clean_row(
                "Auto Save Mode",
                "Automatically persist buffer changes to disk without manual Ctrl+S.",
                div()
                    .h(px(26.0))
                    .px_3()
                    .rounded(px(4.0))
                    .bg(rgba(0xffffff0f))
                    .border_1()
                    .border_color(rgba(0xffffff1a))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(div().text_xs().text_color(theme.text_primary).child("Off"))
                    .child(ui_icon(IconName::ChevronDown, 10.0, theme.text_subtle)),
                theme,
            ))
            .child(render_clean_row(
                "Workspace Trust",
                "Allow autonomous terminal execution and file writing in this workspace.",
                div()
                    .px_2p5()
                    .py_1()
                    .rounded(px(4.0))
                    .bg(rgba(0x22c55e18))
                    .border_1()
                    .border_color(rgba(0x22c55e30))
                    .text_xs()
                    .text_color(theme.status_green)
                    .child("Trusted"),
                theme,
            ))
            .into_any_element();
    }

    // Editor (Screenshot 2 exact parity)
    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(
            div()
                .child(
                    div()
                        .text_base()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.text_primary)
                        .child("EDITOR"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_muted)
                        .mt_0p5()
                        .child("Configure the Monaco editor appearance and behavior."),
                ),
        )
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(theme.text_subtle)
                .child("TEXT & LAYOUT"),
        )
        .child(render_clean_row(
            "Font Size",
            "Editor font size in pixels.",
            div()
                .w(px(76.0))
                .h(px(26.0))
                .px_2p5()
                .rounded(px(4.0))
                .bg(rgba(0xffffff0f))
                .border_1()
                .border_color(rgba(0xffffff1a))
                .flex()
                .items_center()
                .justify_end()
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _e, _w, cx| {
                        this.state.settings.font_size = if this.state.settings.font_size == 14 {
                            16
                        } else {
                            14
                        };
                        this.state.save_preferences();
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_primary)
                        .child(state.settings.font_size.to_string()),
                ),
            theme,
        ))
        .child(render_clean_row(
            "Tab Size",
            "Number of spaces a tab is equal to.",
            div()
                .w(px(76.0))
                .h(px(26.0))
                .px_2p5()
                .rounded(px(4.0))
                .bg(rgba(0xffffff0f))
                .border_1()
                .border_color(rgba(0xffffff1a))
                .flex()
                .items_center()
                .justify_end()
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _e, _w, cx| {
                        this.state.settings.tab_size = if this.state.settings.tab_size == 4 {
                            2
                        } else {
                            4
                        };
                        this.state.save_preferences();
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_primary)
                        .child(state.settings.tab_size.to_string()),
                ),
            theme,
        ))
        .child(render_clean_row(
            "Auto Save",
            "When editor content is automatically saved.",
            div()
                .h(px(26.0))
                .px_3()
                .rounded(px(4.0))
                .bg(rgba(0xffffff0f))
                .border_1()
                .border_color(rgba(0xffffff1a))
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .cursor_pointer()
                .hover(|s| s.bg(theme.bg_hover))
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _event, _window, cx| {
                    this.state.settings.auto_save = this.state.settings.auto_save.next();
                    this.state.settings.auto_save_dirty_since_ms = None;
                    this.state.save_preferences();
                    cx.notify();
                }))
                .child(div().text_xs().text_color(theme.text_primary).child(state.settings.auto_save.label()))
                .child(ui_icon(IconName::ChevronDown, 10.0, theme.text_subtle)),
            theme,
        ))
        .child(render_clean_row(
            "Word Wrap",
            "Controls whether lines should wrap or continue horizontally offscreen.",
            div()
                .h(px(26.0))
                .px_3()
                .rounded(px(4.0))
                .bg(rgba(0xffffff0f))
                .border_1()
                .border_color(rgba(0xffffff1a))
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _e, _w, cx| {
                        this.state.toggle_word_wrap();
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_primary)
                        .child(if word_wrap_active { "On" } else { "Off" }),
                )
                .child(ui_icon(IconName::ChevronDown, 10.0, theme.text_subtle)),
            theme,
        ))
        .child(render_clean_row(
            "Line Numbers",
            "Controls the display of line numbers in the gutter margin.",
            div()
                .h(px(26.0))
                .px_3()
                .rounded(px(4.0))
                .bg(rgba(0xffffff0f))
                .border_1()
                .border_color(rgba(0xffffff1a))
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _e, _w, cx| {
                        this.state.settings.line_numbers = !this.state.settings.line_numbers;
                        this.state.save_preferences();
                        cx.notify();
                    }),
                )
                .child(div().text_xs().text_color(theme.text_primary).child(
                    if state.settings.line_numbers {
                        "On"
                    } else {
                        "Off"
                    },
                ))
                .child(ui_icon(IconName::ChevronDown, 10.0, theme.text_subtle)),
            theme,
        ))
        .child(render_clean_row(
            "Sticky Scroll",
            "Pin active function, struct, and impl scopes to the top of the editor.",
            div()
                .h(px(26.0))
                .px_3()
                .rounded(px(4.0))
                .bg(rgba(0xffffff0f))
                .border_1()
                .border_color(rgba(0xffffff1a))
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _e, _w, cx| {
                        this.state.lang.sticky_scroll.enabled = !this.state.lang.sticky_scroll.enabled;
                        this.state.save_preferences();
                        cx.notify();
                    }),
                )
                .child(div().text_xs().text_color(theme.text_primary).child(
                    if state.lang.sticky_scroll.enabled {
                        "On"
                    } else {
                        "Off"
                    },
                ))
                .child(ui_icon(IconName::ChevronDown, 10.0, theme.text_subtle)),
            theme,
        ))
        .into_any_element()
}

// ─────────────────────────────────────────────────────────────────────────────
// 2. APPEARANCE SECTION (Theme)
// ─────────────────────────────────────────────────────────────────────────────
fn render_appearance_section(
    state: &HadesNativeState,
    _item_idx: usize,
    _query: &str,
    cx: &mut Context<HadesAppView>,
) -> AnyElement {
    let theme = &state.theme;

    // Theme
    div()
        .flex()
        .flex_col()
        .gap_3()
        .child(section_header("THEME & COLOR PALETTES", theme))
        .child(render_setting_card(
            "Color Theme",
            "Select the active visual palette for the workspace, editor, and UI chrome",
            "Appearance",
            div().flex().flex_row().flex_wrap().gap_1p5().children(
                [
                    ("Cursor Dark", "cursor_dark"),
                    ("Tokyo Night", "tokyo_night"),
                    ("Obsidian Black", "obsidian"),
                    ("High Contrast", "high_contrast"),
                ]
                .into_iter()
                .map(|(name, id)| {
                    let is_sel = state.settings.theme_name == id;
                    pill_button(
                        name,
                        is_sel,
                        theme,
                        move |this, _w, cx| {
                            this.state.set_theme(id);
                            cx.notify();
                        },
                        cx,
                    )
                }),
            ),
            theme,
        ))
        .child(render_setting_card(
            "Font Family",
            "Monospace typography used for all code rendering and text editing buffers",
            "Appearance",
            div()
                .px_2p5()
                .py_1()
                .rounded(px(4.0))
                .bg(theme.bg_raised)
                .border_1()
                .border_color(theme.border_subtle)
                .text_xs()
                .text_color(theme.text_primary)
                .child("Cascadia Code, Consolas, monospace"),
            theme,
        ))
        .child(render_setting_card(
            "GPU Renderer Backend",
            "Hardware-accelerated rendering provided by the native gpui runtime",
            "Appearance",
            div()
                .px_2p5()
                .py_1()
                .rounded(px(4.0))
                .bg(rgba(0x22c55e18))
                .border_1()
                .border_color(rgba(0x22c55e30))
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(theme.status_green)
                .child("gpui native renderer · Active"),
            theme,
        ))
        .into_any_element()
}

// ─────────────────────────────────────────────────────────────────────────────
// 3. AI MODELS SECTION (Models, Model Selection, Lemonade, FCC, Inference)
// ─────────────────────────────────────────────────────────────────────────────
fn render_ai_models_section(
    state: &HadesNativeState,
    item_idx: usize,
    _query: &str,
    cx: &mut Context<HadesAppView>,
) -> AnyElement {
    let theme = &state.theme;

    match item_idx {
        1 => {
            // Model Selection — real values from live state
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(section_header("MODEL ROUTING & TASK SELECTION", theme))
                .child(render_setting_card(
                    "Composer & Agent Chat Engine",
                    "Primary model used for multi-file editing and agentic workflows (click to open the live model picker)",
                    "Routing",
                    pill_button(state.models.agent_model.as_str(), true, theme, |this, _w, cx| {
                        this.state.layout.right_open = true;
                        this.state.layout.right_tab =
                            crate::domain::layout::RightSidebarTab::AgentChat;
                        this.state.chat.model_picker_open = true;
                        cx.notify();
                    }, cx),
                    theme,
                ))
                .child(render_setting_card(
                    "Fast Autocomplete & Inline Edit",
                    "Resident local inference model currently serving completions and ghost text",
                    "Routing",
                    pill_button(
                        &state.inference_health.active_model_name(),
                        !state.inference_health.models.is_empty(),
                        theme,
                        |_, _, _| {},
                        cx,
                    ),
                    theme,
                ))
                .into_any_element()
        }
        2 => {
            // Lemonade Local Server — real server state
            let inf = &state.inference_health;
            let vram_label = if inf.vram_total_mb > 0 {
                format!("{} GB VRAM", inf.vram_total_mb / 1024)
            } else {
                "VRAM unknown".to_string()
            };
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(section_header("LEMONADE LOCAL GPU ENGINE", theme))
                .child(render_setting_card(
                    "Local Inference Backend",
                    "Live backend identity and VRAM capacity reported by the resident server",
                    "Lemonade",
                    div()
                        .px_2p5()
                        .py_1()
                        .rounded(px(4.0))
                        .bg(if inf.status == crate::ui::InferenceStatus::Connected {
                            rgba(0x22c55e18)
                        } else {
                            theme.bg_raised
                        })
                        .border_1()
                        .border_color(theme.border_subtle)
                        .text_xs()
                        .text_color(if inf.status == crate::ui::InferenceStatus::Connected {
                            theme.status_green
                        } else {
                            theme.text_subtle
                        })
                        .child(format!(
                            "{} · {} · {}",
                            inf.backend,
                            vram_label,
                            inf.status.label().to_lowercase(),
                        )),
                    theme,
                ))
                .child(render_setting_card(
                    "VRAM In Use",
                    "Dedicated GPU memory currently consumed by active model weights",
                    "Lemonade",
                    div()
                        .px_2p5()
                        .py_1()
                        .rounded(px(4.0))
                        .bg(theme.bg_raised)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .text_xs()
                        .text_color(theme.text_primary)
                        .child(if inf.vram_total_mb > 0 {
                            format!(
                                "{} / {} MB",
                                inf.vram_used_mb, inf.vram_total_mb
                            )
                        } else {
                            "—".to_string()
                        }),
                    theme,
                ))
                .into_any_element()
        }
        3 => {
            // Free Claude Code (FCC)
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(section_header("FREE CLAUDE CODE (FCC) PROXY", theme))
                .child(render_setting_card(
                    "Reverse Proxy Endpoint",
                    "Local loopback proxy multiplexing Claude Code requests across 19+ providers",
                    "FCC",
                    div()
                        .px_2p5()
                        .py_1()
                        .rounded(px(4.0))
                        .bg(theme.bg_raised)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .text_xs()
                        .text_color(theme.text_primary)
                        .child(format!(
                            "http://127.0.0.1:{}/v1",
                            std::env::var("FCC_PORT")
                                .ok()
                                .and_then(|p| p.parse::<u16>().ok())
                                .unwrap_or(8082)
                        )),
                    theme,
                ))
                .into_any_element()
        }
        5 => super::local_ai_view::render_settings_card(state, cx),
        4 => {
            // ── Inference Backend (fully interactive) ──────────────────────────────
            let backend = state.inference.backend.clone();
            let is_kortex = backend == "kortex";
            let is_lemonade = backend == "lemonade";
            let is_openai = backend == "openai";
            let server_running = state.inference.server_running;
            let model_picker_open = state.inference.model_picker_open;
            let route_open = state.inference.route_dropdown_open;
            let route_label = state.inference.route_via.clone();
            let claude_enabled = state.inference.claude_code_cli;
            let selected_model = state.inference.selected_model.clone();
            let models_list = state.models.available.clone();

            // Helper closures — Div doesn't implement Clone so we construct fresh each call
            let mk_radio_active = |accent: gpui_kit::gpui::Rgba| -> gpui_kit::gpui::AnyElement {
                div()
                    .w(px(14.0))
                    .h(px(14.0))
                    .rounded_full()
                    .border_1()
                    .border_color(accent)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(div().w(px(6.0)).h(px(6.0)).rounded_full().bg(accent))
                    .into_any_element()
            };
            let mk_radio_inactive = || -> gpui_kit::gpui::AnyElement {
                div()
                    .w(px(14.0))
                    .h(px(14.0))
                    .rounded_full()
                    .border_1()
                    .border_color(rgba(0xffffff33))
                    .into_any_element()
            };

            div()
                .flex()
                .flex_col()
                .gap_3()
                // ── Header ──
                .child(
                    div()
                        .child(
                            div()
                                .text_base()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_primary)
                                .child("AI Model"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.text_muted)
                                .mt_0p5()
                                .child("Choose your inference backend. Kortex runs Ternary-Bonsai-27B and ROCm models natively on your AMD GPU."),
                        ),
                )
                // ── Kortex ROCmFPX Radio ──────────────────────────────────────────
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .py_2()
                        .px_2()
                        .rounded(px(6.0))
                        .bg(if is_kortex { rgba(0x4f8ef712) } else { rgba(0x00000000) })
                        .border_1()
                        .border_color(if is_kortex { rgba(0x4f8ef740) } else { rgba(0x00000000) })
                        .cursor_pointer()
                        .hover(|s| s.bg(rgba(0xffffff08)))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _e, _w, cx| {
                                this.state.set_ai_inference_backend("kortex");
                                cx.notify();
                            }),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_2p5()
                                .child(if is_kortex { mk_radio_active(theme.accent) } else { mk_radio_inactive() })
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme.text_primary)
                                        .child("Kortex ROCmFPX"),
                                )
                                // model dropdown button
                                .child(
                                    div()
                                        .h(px(20.0))
                                        .px_2()
                                        .rounded(px(3.0))
                                        .bg(rgba(0xffffff10))
                                        .border_1()
                                        .border_color(rgba(0xffffff1a))
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap_1()
                                        .cursor_pointer()
                                        .hover(|s| s.bg(rgba(0xffffff1a)))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _e, _w, cx| {
                                                this.state.toggle_inference_model_picker();
                                                cx.notify();
                                            }),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(if is_kortex {
                                                    theme.text_primary
                                                } else {
                                                    theme.text_muted
                                                })
                                                .child({
                                                    // truncate long model names to 28 chars
                                                    let m = selected_model.as_str();
                                                    if m.chars().count() > 28 { format!("{}…", m.chars().take(27).collect::<String>()) } else { m.to_string() }
                                                }),
                                        )
                                        .child(ui_icon(IconName::ChevronDown, 9.0, theme.text_subtle)),
                                ),
                        )
                        // Start / Stop button + status
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .children(if server_running {
                                    // running: green pulse badge + Stop button
                                    vec![
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap_1()
                                            .child(
                                                div()
                                                    .w(px(6.0))
                                                    .h(px(6.0))
                                                    .rounded_full()
                                                    .bg(theme.status_green),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(theme.status_green)
                                                    .child(":8001 (AMD GPU)"),
                                            )
                                            .into_any_element(),
                                        div()
                                            .px_3()
                                            .py_1()
                                            .rounded(px(4.0))
                                            .bg(rgba(0xff444420))
                                            .border_1()
                                            .border_color(rgba(0xff444440))
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(rgba(0xff7777ff))
                                            .cursor_pointer()
                                            .hover(|s| s.bg(rgba(0xff444440)))
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(|this, _e, _w, cx| {
                                                    this.state.toggle_kortex_server();
                                                    cx.notify();
                                                }),
                                            )
                                            .child("Stop")
                                            .into_any_element(),
                                    ]
                                } else {
                                    vec![
                                        div()
                                            .px_3()
                                            .py_1()
                                            .rounded(px(4.0))
                                            .bg(rgb(0x007acc))
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(rgb(0xffffff))
                                            .cursor_pointer()
                                            .hover(|s| s.bg(rgb(0x0090e0)))
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(|this, _e, _w, cx| {
                                                    this.state.toggle_kortex_server();
                                                    cx.notify();
                                                }),
                                            )
                                            .child("Start")
                                            .into_any_element(),
                                        ui_icon(IconName::Settings, 14.0, theme.text_muted)
                                            .into_any_element(),
                                    ]
                                }),
                        ),
                )
                // ── Model picker dropdown ──────────────────────────────────────────
                .children(model_picker_open.then(|| {
                    div()
                        .mx_2()
                        .mt_neg_1()
                        .rounded(px(6.0))
                        .bg(theme.bg_raised)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .shadow_lg()
                        .overflow_hidden()
                        .child(
                            div()
                                .px_3()
                                .py_1p5()
                                .border_b_1()
                                .border_color(rgba(0xffffff10))
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_subtle)
                                .child("LOCAL GGUF MODELS"),
                        )
                        .children(
                            models_list
                                .iter()
                                .filter(|m| m.contains(".gguf") || m.contains("GGUF"))
                                .cloned()
                                .collect::<Vec<_>>()
                                .into_iter()
                                .map(|model_id| {
                                    let is_active = model_id == selected_model;
                                    let mid = model_id.clone();
                                    div()
                                        .px_3()
                                        .py_1p5()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap_2()
                                        .cursor_pointer()
                                        .bg(if is_active { rgba(0x4f8ef718) } else { rgba(0x00000000) })
                                        .hover(|s| s.bg(rgba(0xffffff0d)))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _e, _w, cx| {
                                                this.state.set_kortex_model(&mid);
                                                cx.notify();
                                            }),
                                        )
                                        .children(is_active.then(|| {
                                            ui_icon(IconName::Check, 10.0, theme.accent)
                                        }))
                                        .children((!is_active).then(|| {
                                            div().w(px(10.0)).h(px(10.0)).into_any_element()
                                        }))
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(if is_active {
                                                    theme.text_primary
                                                } else {
                                                    theme.text_muted
                                                })
                                                .child(model_id),
                                        )
                                }),
                        )
                }))
                // ── Lemonade Radio ────────────────────────────────────────────────
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2p5()
                        .py_1p5()
                        .px_2()
                        .rounded(px(6.0))
                        .bg(if is_lemonade { rgba(0x4f8ef712) } else { rgba(0x00000000) })
                        .border_1()
                        .border_color(if is_lemonade { rgba(0x4f8ef740) } else { rgba(0x00000000) })
                        .cursor_pointer()
                        .hover(|s| s.bg(rgba(0xffffff08)))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _e, _w, cx| {
                                this.state.set_ai_inference_backend("lemonade");
                                cx.notify();
                            }),
                        )
                        .child(if is_lemonade { mk_radio_active(theme.accent) } else { mk_radio_inactive() })
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_primary)
                                .child("Lemonade"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.text_muted)
                                .child("running on :13305 · standard GGUF quants"),
                        ),
                )
                // ── OpenAI-compatible Radio ────────────────────────────────────────
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1p5()
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_2p5()
                                .py_1p5()
                                .px_2()
                                .rounded(px(6.0))
                                .bg(if is_openai { rgba(0x4f8ef712) } else { rgba(0x00000000) })
                                .border_1()
                                .border_color(if is_openai { rgba(0x4f8ef740) } else { rgba(0x00000000) })
                                .cursor_pointer()
                                .hover(|s| s.bg(rgba(0xffffff08)))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _e, _w, cx| {
                                        this.state.set_ai_inference_backend("openai");
                                        cx.notify();
                                    }),
                                )
                                .child(if is_openai { mk_radio_active(theme.accent) } else { mk_radio_inactive() })
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme.text_primary)
                                        .child("OpenAI-compatible API"),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.text_muted)
                                        .child("cloud / LiteLLM / Ollama"),
                                ),
                        )
                        .children(is_openai.then(|| {
                            div()
                                .mx_2()
                                .px_3()
                                .py_1p5()
                                .rounded(px(4.0))
                                .bg(rgba(0xffffff0a))
                                .border_1()
                                .border_color(rgba(0xffffff1a))
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.text_muted)
                                        .child("Endpoint:"),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.text_primary)
                                        .flex_1()
                                        .child(state.inference.openai_url.clone()),
                                )
                        })),
                )
                // ── Divider ────────────────────────────────────────────────────────
                .child(
                    div()
                        .pt_1()
                        .border_t_1()
                        .border_color(rgba(0xffffff0f)),
                )
                // ── Claude Code CLI Checkbox ───────────────────────────────────────
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_start()
                        .gap_2p5()
                        .cursor_pointer()
                        .hover(|s| s.opacity(0.8))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _e, _w, cx| {
                                this.state.toggle_claude_code_cli();
                                cx.notify();
                            }),
                        )
                        .child(
                            div()
                                .mt(px(1.0))
                                .w(px(14.0))
                                .h(px(14.0))
                                .rounded(px(2.0))
                                .border_1()
                                .border_color(if claude_enabled { theme.accent } else { rgba(0xffffff33) })
                                .bg(if claude_enabled { theme.accent } else { rgba(0x00000000) })
                                .flex()
                                .items_center()
                                .justify_center()
                                .children(claude_enabled.then(|| {
                                    ui_icon(IconName::Check, 10.0, rgb(0xffffff))
                                })),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_0p5()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.text_primary)
                                        .child("Run chat through the Claude Code CLI"),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.text_muted)
                                        .child("Same model, but Claude Code's tools, hooks and skills."),
                                ),
                        ),
                )
                // ── Route /v1/messages via ────────────────────────────────────────
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_3()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.text_primary)
                                        .child("Route /v1/messages via"),
                                )
                                .child(
                                    div()
                                        .h(px(26.0))
                                        .px_3()
                                        .rounded(px(4.0))
                                        .bg(rgba(0xffffff0f))
                                        .border_1()
                                        .border_color(rgba(0xffffff1a))
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap_2()
                                        .cursor_pointer()
                                        .hover(|s| s.bg(rgba(0xffffff18)))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _e, _w, cx| {
                                                this.state.toggle_route_dropdown();
                                                cx.notify();
                                            }),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(theme.text_primary)
                                                .child(route_label.clone()),
                                        )
                                        .child(ui_icon(IconName::ChevronDown, 10.0, theme.text_subtle)),
                                ),
                        )
                        // Route dropdown menu
                        .children(route_open.then(|| {
                            let routes = [
                                "Auto (Kortex proxy if running)",
                                "Lemonade direct (:13305)",
                                "Kortex llama-server direct (:8001)",
                                "Cloud Provider direct",
                            ];
                            div()
                                .mt(px(2.0))
                                .ml(px(120.0))
                                .rounded(px(6.0))
                                .bg(theme.bg_raised)
                                .border_1()
                                .border_color(theme.border_subtle)
                                .shadow_lg()
                                .overflow_hidden()
                                .children(routes.into_iter().map(|r| {
                                    let is_active = route_label == r;
                                    let r_owned = r.to_string();
                                    div()
                                        .px_3()
                                        .py_1p5()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap_2()
                                        .cursor_pointer()
                                        .bg(if is_active { rgba(0x4f8ef718) } else { rgba(0x00000000) })
                                        .hover(|s| s.bg(rgba(0xffffff0d)))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _e, _w, cx| {
                                                this.state.set_route_messages_via(&r_owned);
                                                cx.notify();
                                            }),
                                        )
                                        .children(is_active.then(|| {
                                            ui_icon(IconName::Check, 10.0, theme.accent)
                                        }))
                                        .children((!is_active).then(|| {
                                            div().w(px(10.0)).h(px(10.0)).into_any_element()
                                        }))
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(if is_active { theme.text_primary } else { theme.text_muted })
                                                .child(r),
                                        )
                                }))
                        }))
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.text_muted)
                                .mt_0p5()
                                .child("Kortex adds prefix-cache reuse + harness compression on the Claude Code path. Lemonade direct is the plain Anthropic adapter. Applies to the Claude terminal too."),
                        ),
                )
                .into_any_element()
        }
        _ => {
            // Models & API Keys (Item 0)
            let inf = &state.inference_health;
            let inf_connected = inf.status == crate::ui::InferenceStatus::Connected;
            let inf_color = if inf_connected {
                theme.status_green
            } else if inf.status == crate::ui::InferenceStatus::Checking {
                rgb(0xf59e0b)
            } else {
                rgb(0xf43f5e)
            };
            let inf_bg = if inf_connected {
                rgba(0x22c55e18)
            } else {
                theme.bg_raised
            };
            let inf_label = format!("● {} ({})", inf.status.label(), inf.backend);
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(section_header("MODELS & API KEYS", theme))
                .child(render_api_key_card(
                    "Anthropic Claude 3.5 Sonnet",
                    "State-of-the-art coding and agentic execution. Uses ANTHROPIC_API_KEY (sk-ant-...)",
                    "anthropic",
                    &state.models.anthropic_key,
                    theme,
                    cx,
                ))
                .child(render_api_key_card(
                    "OpenAI GPT-4o",
                    "Multimodal reasoning and tool orchestration. Uses OPENAI_API_KEY (sk-...)",
                    "openai",
                    &state.models.openai_key,
                    theme,
                    cx,
                ))
                .child(render_api_key_card(
                    "Google Gemini 1.5 Pro & 2.0 Flash",
                    "Fast context processing and long-horizon planning. Uses GEMINI_API_KEY (AIza...)",
                    "google",
                    &state.models.gemini_key,
                    theme,
                    cx,
                ))
                .child(render_api_key_card(
                    "DeepSeek V3 & R1",
                    "High-efficiency reasoning and open-weights architecture. Uses DEEPSEEK_API_KEY (sk-...)",
                    "deepseek",
                    &state.models.deepseek_key,
                    theme,
                    cx,
                ))
                .child(render_api_key_card(
                    "ModelScope (Qwen Ambassador)",
                    "Alibaba ModelScope cloud inference (Qwen-Max, Qwen-Plus, Qwen2.5-Coder-32B). Uses MODELSCOPE_API_KEY",
                    "modelscope",
                    &state.models.modelscope_key,
                    theme,
                    cx,
                ))
                .child(render_setting_card(
                    "Local Inference Backend",
                    "Live status of the resident local model server (Lemonade :13305 or Kortex :8001)",
                    "Provider",
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .px_2p5()
                        .py_0p5()
                        .rounded(px(4.0))
                        .bg(inf_bg)
                        .text_xs()
                        .text_color(inf_color)
                        .child(inf_label),
                    theme,
                ))
                .into_any_element()
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 4. AGENT SECTION (Chat & Agent, Permissions, Skill Store, Specs)
// ─────────────────────────────────────────────────────────────────────────────
fn render_agent_section(
    state: &HadesNativeState,
    item_idx: usize,
    _query: &str,
    cx: &mut Context<HadesAppView>,
) -> AnyElement {
    let theme = &state.theme;

    match item_idx {
        1 => {
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(section_header("AGENT SAFETY & PERMISSION BOUNDS", theme))
                .child(render_toggle_card(
                    "Auto-Approve Terminal Commands",
                    "Allow AI Agent to execute shell commands in the background without interactive confirmation dialogs",
                    "Permissions",
                    state.settings.auto_approve_terminal,
                    |this, _w, cx| {
                        this.state.settings.auto_approve_terminal = !this.state.settings.auto_approve_terminal;
                        this.state.save_preferences();
                        cx.notify();
                    },
                    theme,
                    cx,
                ))
                .child(render_toggle_card(
                    "Auto-Approve File Modifications",
                    "Permit autonomous write_to_file and replace_file_content within the workspace root",
                    "Permissions",
                    state.settings.auto_approve_file_write,
                    |this, _w, cx| {
                        this.state.settings.auto_approve_file_write = !this.state.settings.auto_approve_file_write;
                        this.state.save_preferences();
                        cx.notify();
                    },
                    theme,
                    cx,
                ))
                .child(render_toggle_card(
                    "Prevent Outbound Network Access",
                    "Force every AI request onto the local backend: cloud BYOK providers are unreachable while this is on",
                    "Permissions",
                    state.settings.block_outbound_network,
                    |this, _w, cx| {
                        this.state.settings.block_outbound_network = !this.state.settings.block_outbound_network;
                        this.state.save_preferences();
                        let note = if this.state.settings.block_outbound_network {
                            "Outbound network blocked: all AI requests now stay on localhost."
                        } else {
                            "Outbound network allowed: cloud BYOK providers are reachable again."
                        };
                        this.state.toast_manager.push_info(note);
                        cx.notify();
                    },
                    theme,
                    cx,
                ))
                .child(super::security_settings::render(state, cx))
                .into_any_element()
        }
        2 => {
            // Skill Store — real workspace workflows
            let workflows = state.workspace_workflows();
            if workflows.is_empty() {
                return div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(section_header("AGENT SKILL STORE & EXTENSIONS", theme))
                    .child(crate::ui::empty_state(
                        "No workflows found",
                        theme,
                    ))
                    .into_any_element();
            }
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(section_header("AGENT SKILL STORE & EXTENSIONS", theme))
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_subtle)
                        .child(format!(
                            "{} workspace workflow(s): clicking one runs it in the agent chat via /name",
                            workflows.len()
                        )),
                )
                .children(workflows.into_iter().map(|(name, desc, steps)| {
                    let name_for_click = name.clone();
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .p_3()
                        .rounded(px(6.0))
                        .border_1()
                        .border_color(theme.border_subtle)
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _e, _w, cx| {
                                this.state.chat.composer = format!("/{name_for_click} ");
                                this.state.layout.right_open = true;
                                this.state.layout.right_tab =
                                    crate::domain::layout::RightSidebarTab::AgentChat;
                                this.state.toast_manager.push_info(&format!(
                                    "Workflow /{name_for_click} queued in agent chat"
                                ));
                                cx.notify();
                            }),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_0p5()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme.text_primary)
                                        .child(format!("/{name}")),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.text_subtle)
                                        .child(desc),
                                ),
                        )
                        .child(
                            div()
                                .px_2()
                                .py_0p5()
                                .rounded(px(3.0))
                                .bg(rgba(0x22c55e18))
                                .text_xs()
                                .text_color(theme.status_green)
                                .child(format!("{steps} steps")),
                        )
                }))
                .into_any_element()
        }
        3 => {
            // Specs & Workflow — real plan-approval setting
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(section_header("SPEC-DRIVEN DEVELOPMENT WORKFLOW", theme))
                .child(render_toggle_card(
                    "Mandatory Implementation Plan Approval",
                    "Require interactive user sign-off on implementation_plan.md before the agent modifies code; a system directive is injected into every autonomous run while enabled",
                    "Workflow",
                    state.settings.require_plan_approval,
                    |this, _w, cx| {
                        this.state.settings.require_plan_approval = !this.state.settings.require_plan_approval;
                        this.state.save_preferences();
                        let note = if this.state.settings.require_plan_approval {
                            "Plan approval required: agents now gate edits on user sign-off."
                        } else {
                            "Plan approval off: agents may edit files directly."
                        };
                        this.state.toast_manager.push_info(note);
                        cx.notify();
                    },
                    theme,
                    cx,
                ))
                .into_any_element()
        }
        _ => {
            // Chat & Agent (Item 0)
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(section_header("AGENT CHAT & COGNITIVE REASONING", theme))
                .child(render_setting_card(
                    "Default Reasoning Effort",
                    "Controls the depth of thought loops before code edits are formulated",
                    "Agent",
                    div()
                        .flex()
                        .flex_row()
                        .gap_1p5()
                        .children(["Low", "Medium", "High"].into_iter().map(|effort| {
                            let is_sel = state.settings.reasoning_effort == effort;
                            pill_button(effort, is_sel, theme, move |this, _w, cx| {
                                this.state.settings.reasoning_effort = effort.to_string();
                                this.state.save_preferences();
                                cx.notify();
                            }, cx)
                        })),
                    theme,
                ))
                .child(render_setting_card(
                    "Temperature",
                    "Model generation entropy (set per request and persisted across restarts)",
                    "Agent",
                    div()
                        .flex()
                        .flex_row()
                        .gap_1p5()
                        .children(
                            ["0.2", "0.4", "0.7"].into_iter().map(|t| {
                                let is_sel = (state.settings.agent_temperature - t.parse::<f32>().unwrap()).abs() < f32::EPSILON;
                                pill_button(
                                    t,
                                    is_sel,
                                    theme,
                                    move |this, _w, cx| {
                                        this.state.settings.agent_temperature = t.parse::<f32>().unwrap();
                                        this.state.save_preferences();
                                        cx.notify();
                                    },
                                    cx,
                                )
                            }),
                        ),
                    theme,
                ))
                .child(render_setting_card(
                    "Reasoning Budget",
                    "Maximum tokens budgeted for extended thinking over a generation turn",
                    "Agent",
                    div()
                        .flex()
                        .flex_row()
                        .gap_1p5()
                        .children(
                            ["1024", "4096", "8192"].into_iter().map(|b| {
                                let is_sel = state.settings.agent_reasoning_budget
                                    == b.parse::<u32>().unwrap();
                                pill_button(
                                    b,
                                    is_sel,
                                    theme,
                                    move |this, _w, cx| {
                                        this.state.settings.agent_reasoning_budget =
                                            b.parse::<u32>().unwrap();
                                        this.state.save_preferences();
                                        cx.notify();
                                    },
                                    cx,
                                )
                            }),
                        ),
                    theme,
                ))
                .into_any_element()
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 5. ADDITIONAL MODULES SECTION (Module Installer, Platform Status)
// ─────────────────────────────────────────────────────────────────────────────
fn render_extensions_section(
    _state: &HadesNativeState,
    item_idx: usize,
    _query: &str,
    _cx: &mut Context<HadesAppView>,
) -> AnyElement {
    let theme = &_state.theme;

    if item_idx == 1 {
        // Platform Status — real host/runtime facts
        let os = std::env::consts::OS;
        let arch = std::env::consts::ARCH;
        let renderer = match os {
            "windows" => "gpui native renderer (DirectX)",
            "macos" => "gpui native renderer (Metal)",
            _ => "gpui native renderer",
        };
        let terminal = if os == "windows" {
            "portable-pty (ConPTY)"
        } else {
            "portable-pty (openpty)"
        };
        let rows: [(&str, String, bool); 4] = [
            ("Host OS", format!("{os} ({arch})"), true),
            ("Rendering Backend", renderer.to_string(), true),
            ("Terminal", terminal.to_string(), true),
            (
                "Application Version",
                format!("vscodium-rust {}", env!("CARGO_PKG_VERSION")),
                true,
            ),
        ];
        return div()
            .flex()
            .flex_col()
            .gap_3()
            .child(section_header(
                "NATIVE HOST PLATFORM & RUNTIME HEALTH",
                theme,
            ))
            .children(
                rows.into_iter()
                    .map(|(key, val, ok)| {
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .p_3()
                            .rounded(px(6.0))
                            .bg(theme.bg_card)
                            .border_1()
                            .border_color(theme.border_subtle)
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(theme.text_primary)
                                    .child(key),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(if ok {
                                        theme.status_green
                                    } else {
                                        rgb(0xef4444)
                                    })
                                    .child(val),
                            )
                    }),
            )
            .into_any_element();
    }

    // Built-in modules — compiled into this native build, not separately installable
    div()
        .flex()
        .flex_col()
        .gap_3()
        .child(section_header("BUILT-IN MODULES", theme))
        .child(
            div()
                .text_xs()
                .text_color(theme.text_subtle)
                .child("These capabilities are compiled into the native binary and are always available."),
        )
        .children(
            [
                (
                    "Vision Grounding Sidecar",
                    "Local multimodal desktop analysis via discoverable vision models",
                ),
                (
                    "Memory Offload Manager",
                    "Quantized .aim context offloader for long agent sessions",
                ),
                (
                    "Account & Cloud Gateway",
                    "Cyber-Ifrit subscription sessions and BYOK provider routing",
                ),
            ]
            .into_iter()
            .map(|(mod_name, desc)| {
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .p_3()
                    .rounded(px(6.0))
                    .bg(theme.bg_card)
                    .border_1()
                    .border_color(theme.border_subtle)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_0p5()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(theme.text_primary)
                                    .child(mod_name),
                            )
                            .child(div().text_xs().text_color(theme.text_subtle).child(desc)),
                    )
                    .child(
                        div()
                            .px_2()
                            .py_0p5()
                            .rounded(px(3.0))
                            .bg(rgba(0x22c55e18))
                            .text_xs()
                            .text_color(theme.status_green)
                            .child("Built-in"),
                    )
            }),
        )
        .into_any_element()
}

// ─────────────────────────────────────────────────────────────────────────────
// 6. PRIVACY & ACCOUNT (Account, Enterprise, Privacy)
// ─────────────────────────────────────────────────────────────────────────────
fn render_privacy_account_section(
    state: &HadesNativeState,
    item_idx: usize,
    _query: &str,
    cx: &mut Context<HadesAppView>,
) -> AnyElement {
    let theme = &state.theme;

    if item_idx == 1 {
        // Enterprise — real network isolation policy (same flag as Permissions)
        return div()
            .flex()
            .flex_col()
            .gap_3()
            .child(section_header("ENTERPRISE GOVERNANCE", theme))
            .child(render_toggle_card(
                "Air-Gapped Offline Enforcement",
                "Sever all external model APIs and cloud routing: every AI request is forced onto the local backend (the same flag as Prevent Outbound Network Access)",
                "Enterprise",
                state.settings.block_outbound_network,
                |this, _w, cx| {
                    this.state.settings.block_outbound_network = !this.state.settings.block_outbound_network;
                    this.state.save_preferences();
                    let note = if this.state.settings.block_outbound_network {
                        "Air-gapped mode active: cloud providers unreachable."
                    } else {
                        "Air-gapped mode off: cloud providers reachable."
                    };
                    this.state.toast_manager.push_info(note);
                    cx.notify();
                },
                theme,
                cx,
            ))
            .into_any_element();
    }

    if item_idx == 2 {
        // Privacy
        return div()
            .flex()
            .flex_col()
            .gap_3()
            .child(section_header("PRIVACY & TELEMETRY", theme))
            .child(render_toggle_card(
                "Telemetry & Diagnostics",
                "Send anonymous crash reports and editor usage metrics to improve VSCodium",
                "Privacy",
                state.settings.telemetry,
                |this, _w, cx| {
                    this.state.settings.telemetry = !this.state.settings.telemetry;
                    this.state.save_preferences();
                    cx.notify();
                },
                theme,
                cx,
            ))
            .child(render_setting_card(
                "Purge Conversation Cache",
                "Permanently delete local agent conversation transcripts and scratch data",
                "Privacy",
                div()
                    .px_2p5()
                    .py_1()
                    .rounded(px(4.0))
                    .bg(rgba(0xef444420))
                    .border_1()
                    .border_color(rgba(0xef444440))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgba(0xef444430)))
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(0xef4444))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _e, _w, cx| {
                            this.state.purge_conversation_cache();
                            cx.notify();
                        }),
                    )
                    .child("Purge Cache"),
                theme,
            ))
            .into_any_element();
    }

    // Account (Item 0) — no sign-in system in the native shell
    div()
        .flex()
        .flex_col()
        .gap_3()
        .child(section_header("DEVELOPER PROFILE", theme))
        .child(render_setting_card(
            "Account Status",
            "No sign-in required — local inference is free and runs entirely on this machine",
            "Account",
            div()
                .flex()
                .items_center()
                .gap_1p5()
                .px_2p5()
                .py_0p5()
                .rounded(px(4.0))
                .bg(rgba(0x22c55e18))
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(theme.status_green)
                .child("● Local Mode (Community Edition)"),
            theme,
        ))
        .child(render_setting_card(
            "Cloud Models",
            "Add provider API keys under AI Models → BYOK to reach cloud models; local models need no account",
            "Account",
            pill_button("Manage in AI Models", false, theme, |this, _w, cx| {
                this.state.settings.category = 0;
                this.state.settings.item = 0;
                cx.notify();
            }, cx),
            theme,
        ))
        .into_any_element()
}

// ─────────────────────────────────────────────────────────────────────────────
// 7. KEYBOARD SECTION (Keyboard Shortcuts)
// ─────────────────────────────────────────────────────────────────────────────
fn render_keyboard_section(
    _state: &HadesNativeState,
    _item_idx: usize,
    _query: &str,
    _cx: &mut Context<HadesAppView>,
) -> AnyElement {
    let theme = &_state.theme;

    div()
        .flex()
        .flex_col()
        .gap_3()
        .child(section_header("KEYBOARD SHORTCUTS CATALOG", theme))
        .children(
            [
                ("Quick Open File", "Ctrl+P", "File Navigation"),
                ("Command Palette", "Ctrl+Shift+P", "General"),
                ("Toggle AI Chat Composer", "Ctrl+L", "AI Assistant"),
                ("Inline Code Edit (Composer)", "Ctrl+K", "AI Assistant"),
                ("Toggle Terminal Panel", "Ctrl+`", "Terminal"),
                ("Toggle Soft Word Wrap", "Alt+Z", "Editor"),
                ("Run Project Target", "F5", "Debugger"),
                ("Format Document", "Shift+Alt+F", "Editor"),
                ("Search Across Files", "Ctrl+Shift+F", "Search"),
                ("Close Active Tab", "Ctrl+W", "Editor Tabs"),
            ]
            .into_iter()
            .map(|(action, chord, cat)| {
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .p_2p5()
                    .rounded(px(4.0))
                    .bg(theme.bg_card)
                    .border_1()
                    .border_color(theme.border_subtle)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(theme.text_primary)
                                    .child(action),
                            )
                            .child(
                                div()
                                    .px_1p5()
                                    .py_0p5()
                                    .rounded(px(3.0))
                                    .bg(theme.bg_raised)
                                    .text_xs()
                                    .text_color(theme.text_subtle)
                                    .child(cat),
                            ),
                    )
                    .child(
                        div()
                            .px_2()
                            .py_1()
                            .rounded(px(3.0))
                            .bg(theme.bg_raised)
                            .border_1()
                            .border_color(theme.border_subtle)
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme.accent)
                            .child(chord),
                    )
            }),
        )
        .into_any_element()
}

// ─────────────────────────────────────────────────────────────────────────────
// 8. ADVANCED SECTION (APEX, Vector Index, Kortex, Memory, Steering, Hooks, LSP, MCP, PyTorch)
// ─────────────────────────────────────────────────────────────────────────────
fn render_advanced_section(
    state: &HadesNativeState,
    item_idx: usize,
    _query: &str,
    cx: &mut Context<HadesAppView>,
) -> AnyElement {
    let theme = &state.theme;

    match item_idx {
        1 => {
            // Vector Index — real stats from the on-disk index
            let stats = state.vector_search.stats_snapshot();
            let (files, chunks, symbols, index_mb, last_indexed) =
                if let Some(s) = stats {
                    (
                        s.total_files,
                        s.total_chunks,
                        s.total_symbols,
                        s.index_size_bytes as f64 / (1024.0 * 1024.0),
                        s.last_indexed
                            .map(|t| {
                                std::time::UNIX_EPOCH
                                    .checked_add(std::time::Duration::from_secs(t))
                                    .map(|dt| {
                                        let d = std::time::SystemTime::now()
                                            .duration_since(dt)
                                            .unwrap_or(std::time::Duration::ZERO);
                                        format!(
                                            "{} min ago",
                                            (d.as_secs() as usize) / 60
                                        )
                                    })
                                    .unwrap_or_else(|| "in progress".to_string())
                            })
                            .unwrap_or_else(|| "never".to_string()),
                    )
                } else {
                    (0, 0, 0, 0.0, "not indexed".to_string())
                };
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(section_header("VECTOR INDEX & SEMANTIC SEARCH", theme))
                .child(render_setting_card(
                    "Indexed Files",
                    "Files tokenized into the workspace semantic index on this run",
                    "Index",
                    pill_button(
                        &files.to_string(),
                        files > 0,
                        theme,
                        |_, _, _| {},
                        cx,
                    ),
                    theme,
                ))
                .child(render_setting_card(
                    "Chunks & Symbols",
                    "Semantic retrieval units and extracted symbol definitions",
                    "Index",
                    div()
                        .px_2p5()
                        .py_1()
                        .rounded(px(4.0))
                        .bg(theme.bg_raised)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .text_xs()
                        .text_color(theme.text_primary)
                        .child(format!("{chunks} chunks · {symbols} symbols")),
                    theme,
                ))
                .child(render_setting_card(
                    "Index Size & Last Build",
                    "On-disk footprint and time since the last full re-index",
                    "Index",
                    div()
                        .px_2p5()
                        .py_1()
                        .rounded(px(4.0))
                        .bg(theme.bg_raised)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .text_xs()
                        .text_color(theme.text_primary)
                        .child(format!(
                            "{index_mb:.1} MB · last built {last_indexed}"
                        )),
                    theme,
                ))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap_1p5()
                        .child(
                            pill_button(
                                "Re-index now",
                                false,
                                theme,
                                move |this, _w, cx| {
                                    let idx = this.state.vector_search.clone();
                                    std::thread::spawn(move || {
                                        if let Some(ix) = idx.indexer.clone() {
                                            let rt = match tokio::runtime::Builder::new_current_thread()
                                                .enable_all()
                                                .build()
                                            {
                                                Ok(r) => r,
                                                Err(_) => return,
                                            };
                                            let _ = rt.block_on(ix.index_codebase());
                                        }
                                    });
                                    crate::panels::vector_search::refresh_stats(
                                        &mut this.state.vector_search,
                                        &this.state.workspace.root,
                                    );
                                    this.state
                                        .toast_manager
                                        .push_info("Vector index rebuild queued");
                                    cx.notify();
                                },
                                cx,
                            ),
                        )
                        .into_any_element(),
                )
                .into_any_element()
        }
        2 => {
            // Kortex / AIM — real embedding model + real memory store
            // Values mirror crates/engine/src/domain/indexing/embeddings.rs (the module is
            // pub(crate), so they are re-declared here rather than imported).
            let embed_model = "Qwen3-Embedding-0.6B-GGUF".to_string();
            let embed_dims = 1024usize;
            let embed_url = std::env::var("LEMONADE_URL")
                .unwrap_or_else(|_| "http://localhost:13305".to_string());
            let aim_files = state.workspace.root.join(".aim");
            let persisted_msgs = HadesNativeState::load_persisted_kortex_messages(
                &state.workspace.root,
            )
            .len();
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(section_header("KORTEX CONTEXT VECTOR INDEX & AIM", theme))
                .child(render_setting_card(
                    "Embedding Model",
                    "Model producing the embeddings stored in the workspace vector index",
                    "Kortex",
                    div()
                        .px_2p5()
                        .py_1()
                        .rounded(px(4.0))
                        .bg(theme.bg_raised)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .text_xs()
                        .text_color(theme.text_primary)
                        .child(format!("{embed_model} ({embed_dims}-dim)")),
                    theme,
                ))
                .child(render_setting_card(
                    "Embedding Endpoint",
                    "Local server serving /v1/embeddings for chunk and query vectors",
                    "Kortex",
                    div()
                        .flex()
                        .flex_row()
                        .gap_1p5()
                        .child(
                            div()
                                .px_2p5()
                                .py_1()
                                .rounded(px(4.0))
                                .bg(theme.bg_raised)
                                .border_1()
                                .border_color(theme.border_subtle)
                                .text_xs()
                                .text_color(theme.text_primary)
                                .child(embed_url),
                        )
                        .into_any_element(),
                    theme,
                ))
                .child(render_setting_card(
                    "Persisted Session Memory",
                    "Agent conversation turns persisted to the workspace .aim memory store",
                    "Kortex",
                    pill_button(
                        &format!("{persisted_msgs} messages"),
                        persisted_msgs > 0,
                        theme,
                        |_, _, _| {},
                        cx,
                    ),
                    theme,
                ))
                .child(render_setting_card(
                    "Memory Store Location",
                    "On-disk directory backing .aim conversation persistence",
                    "Kortex",
                    div()
                        .px_2p5()
                        .py_1()
                        .rounded(px(4.0))
                        .bg(theme.bg_raised)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .text_xs()
                        .text_color(theme.text_primary)
                        .child(if aim_files.is_dir() {
                            aim_files.display().to_string()
                        } else {
                            "No .aim directory yet — created on first persisted session".to_string()
                        }),
                    theme,
                ))
                .into_any_element()
        }
        3 => {
            // Memory (.aim) — real on-disk conversation memory (cached with 5-sec TTL to avoid frame drops)
            static AIM_MEMORY_CACHE: std::sync::OnceLock<
                std::sync::Mutex<
                    std::collections::HashMap<
                        std::path::PathBuf,
                        (std::time::Instant, Vec<(String, u64)>, usize),
                    >,
                >,
            > = std::sync::OnceLock::new();
            let cache_lock = AIM_MEMORY_CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
            let (files, persisted) = {
                let mut cached = None;
                if let Ok(guard) = cache_lock.lock() {
                    if let Some((ts, f, p)) = guard.get(&state.workspace.root) {
                        if ts.elapsed() < std::time::Duration::from_secs(5) {
                            cached = Some((f.clone(), *p));
                        }
                    }
                }
                if let Some(res) = cached {
                    res
                } else {
                    let aim_dir = state.workspace.root.join(".aim");
                    let mut fresh_files = Vec::new();
                    if let Ok(entries) = std::fs::read_dir(&aim_dir) {
                        for e in entries.flatten() {
                            let p = e.path();
                            if p.extension().map(|x| x == "aim").unwrap_or(false) {
                                let size = e.metadata().map(|m| m.len()).unwrap_or(0);
                                fresh_files.push((
                                    p.file_name()
                                        .map(|s| s.to_string_lossy().to_string())
                                        .unwrap_or_default(),
                                    size,
                                ));
                            }
                        }
                    }
                    let p_count = HadesNativeState::load_persisted_kortex_messages(
                        &state.workspace.root,
                    )
                    .len();
                    if let Ok(mut guard) = cache_lock.lock() {
                        guard.insert(
                            state.workspace.root.clone(),
                            (std::time::Instant::now(), fresh_files.clone(), p_count),
                        );
                    }
                    (fresh_files, p_count)
                }
            };
            let mut col = div()
                .flex()
                .flex_col()
                .gap_3()
                .child(section_header("AIM CONVERSATION MEMORY (.aim)", theme))
                .child(render_setting_card(
                    "Persisted Turns",
                    "Agent conversation messages loaded from the workspace memory store",
                    "Memory",
                    pill_button(
                        &format!("{persisted} messages"),
                        persisted > 0,
                        theme,
                        |_, _, _| {},
                        cx,
                    ),
                    theme,
                ));
            if files.is_empty() {
                col = col.child(crate::ui::empty_state(
                    "No .aim memory files yet — a session is persisted on the first agent turn.",
                    theme,
                ));
            } else {
                for (name, size) in files {
                    col = col.child(render_clean_row(
                        &name,
                        &format!("{:.1} KB", size as f64 / 1024.0),
                        pill_button("Delete", false, theme, {
                            let name = name.clone();
                            move |this, _w, cx| {
                                let p = this.state.workspace.root.join(".aim").join(&name);
                                if std::fs::remove_file(&p).is_ok() {
                                    this.state.toast_manager.push_success(&format!(
                                        "Deleted {name}"
                                    ));
                                }
                                cx.notify();
                            }
                        }, cx),
                        theme,
                    ));
                }
            }
            col.child(
                div().flex().flex_row().gap_1p5().child(pill_button(
                    "Purge all conversation memory",
                    false,
                    theme,
                    |this, _w, cx| {
                        this.state.purge_conversation_cache();
                        cx.notify();
                    },
                    cx,
                )),
            )
            .into_any_element()
        }
        4 => {
            // Steering & Rules — real workspace rule scan
            let rules = state.workspace_rules();
            if rules.is_empty() {
                return div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(section_header("STEERING & RULES", theme))
                    .child(crate::ui::empty_state(
                        "No rule files found. Add markdown rules to .agents/rules/, .agent/rules/, or .cursor/rules/ to steer the agent.",
                        theme,
                    ))
                    .into_any_element();
            }
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(section_header("STEERING & RULES", theme))
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_subtle)
                        .child(format!(
                            "{} rule file(s) discovered and applied to agent context",
                            rules.len()
                        )),
                )
                .children(rules.into_iter().map(|(file, title)| {
                    render_clean_row(
                        &file,
                        if title.is_empty() { "—" } else { &title },
                        pill_button("Active", true, theme, |_, _, _| {}, cx),
                        theme,
                    )
                    .into_any_element()
                }))
                .into_any_element()
        }
        5 => {
            // Hooks & Lifecycle — real agent_hooks list
            let hooks = state.agent_hooks.clone();
            if hooks.is_empty() {
                return div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(section_header("HOOKS & LIFECYCLE", theme))
                    .child(crate::ui::empty_state(
                        "No hooks configured. Hooks run a prompt when a file-path pattern matches.",
                        theme,
                    ))
                    .into_any_element();
            }
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(section_header("HOOKS & LIFECYCLE", theme))
                .children(hooks.into_iter().map(|h| {
                    let id = h.id.clone();
                    let id_toggle = id.clone();
                    render_clean_row(
                        &h.pattern,
                        &h.prompt,
                        div()
                            .flex()
                            .flex_row()
                            .gap_1p5()
                            .child(pill_button(
                                if h.enabled { "Enabled" } else { "Disabled" },
                                h.enabled,
                                theme,
                                move |this, _w, cx| {
                                    this.state.toggle_hook(&id_toggle);
                                    cx.notify();
                                },
                                cx,
                            ))
                            .child(pill_button(
                                "Delete",
                                false,
                                theme,
                                move |this, _w, cx| {
                                    this.state.delete_hook(&id);
                                    cx.notify();
                                },
                                cx,
                            )),
                        theme,
                    )
                    .into_any_element()
                }))
                .into_any_element()
        }
        6 => {
            // Language Servers — real LSP detection
            let (servers, running) = match state.lang.lsp.lock() {
                Ok(g) => (g.detected_servers.clone(), g.clients.len()),
                Err(_) => (Vec::new(), 0),
            };
            let mut col = div()
                .flex()
                .flex_col()
                .gap_3()
                .child(section_header("LANGUAGE SERVERS", theme))
                .child(render_setting_card(
                    "Running Clients",
                    "Language server processes currently attached to open documents",
                    "LSP",
                    pill_button(
                        &running.to_string(),
                        running > 0,
                        theme,
                        |_, _, _| {},
                        cx,
                    ),
                    theme,
                ));
            if servers.is_empty() {
                col = col.child(crate::ui::empty_state(
                    "No language servers detected on this host. Bundled servers are found under binaries/lsp.",
                    theme,
                ));
            } else {
                for s in servers {
                    col = col.child(render_clean_row(
                        &s.language,
                        &format!("{} {}", s.command, s.args.join(" ")),
                        pill_button("Detected", true, theme, |_, _, _| {}, cx),
                        theme,
                    ));
                }
            }
            col.into_any_element()
        }
        7 => {
            // MCP & Tools — real MCP store state
            let servers = state.mcp_store.installed_servers.clone();
            let enabled = state.mcp_store.enabled_server_count();
            let mut col = div()
                .flex()
                .flex_col()
                .gap_3()
                .child(section_header("MCP & TOOLS", theme))
                .child(render_setting_card(
                    "Enabled Servers",
                    "Model Context Protocol servers currently exposed to the agent",
                    "MCP",
                    pill_button(
                        &format!("{enabled} / {}", servers.len()),
                        enabled > 0,
                        theme,
                        |_, _, _| {},
                        cx,
                    ),
                    theme,
                ));
            if servers.is_empty() {
                col = col.child(crate::ui::empty_state(
                    "No MCP servers installed. Add one from the MCP Store panel.",
                    theme,
                ));
            } else {
                for s in servers {
                    col = col.child(render_clean_row(
                        &s.name,
                        &format!("{} {}", s.command, s.args.join(" ")),
                        pill_button(
                            if s.enabled { "Enabled" } else { "Disabled" },
                            s.enabled,
                            theme,
                            {
                                let name = s.name.clone();
                                move |this, _w, cx| {
                                    if let Some(entry) = this
                                        .state
                                        .mcp_store
                                        .installed_servers
                                        .iter_mut()
                                        .find(|e| e.name == name)
                                    {
                                        entry.enabled = !entry.enabled;
                                    }
                                    cx.notify();
                                }
                            },
                            cx,
                        ),
                        theme,
                    ));
                }
            }
            col.into_any_element()
        }
        8 => {
            // PyTorch ML Studio Card (Matching PyTorchLaunchCard in SettingsPage.tsx)
            div()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .p_8()
                .rounded(px(8.0))
                .bg(theme.bg_card)
                .border_1()
                .border_color(theme.border_subtle)
                .gap_3()
                .child(ui_icon(IconName::Flame, 36.0, rgb(0xf97316)))
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.text_primary)
                        .child("PyTorch ML Studio")
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_muted)
                        .text_center()
                        .child("Train, fine-tune, and monitor local models with GPU VRAM and compute utilization.")
                )
                .child(
                    div()
                        .px_4()
                        .py_2()
                        .rounded(px(4.0))
                        .bg(rgb(0x007acc))
                        .hover(|s| s.bg(rgb(0x0066aa)))
                        .cursor_pointer()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(0xffffff))
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _e, _w, cx| {
                            this.state.set_activity(crate::domain::layout::ActivityTab::PyTorchStudio);
                            this.state.layout.left_open = true;
                            cx.notify();
                        }))
                        .child("Open ML Studio")
                )
                .into_any_element()
        }
        _ => {
            // APEX Intelligence — real per-engine model overrides
            let engines: [(&'static str, &'static str, &'static str); 6] = [
                ("architect", "Architect", "System design & architecture recommendations"),
                ("threat", "Threat Model", "Security threat analysis & red team"),
                ("perf", "Performance", "Code optimization suggestions"),
                ("self_improve", "Self-Improve", "Code self-correction & refactoring"),
                ("explainer", "Explainer", "Code explanation & documentation"),
                ("multi_system", "Multi-System", "Cross-system coordination"),
            ];
            let tier_label = match ::engine::gpu_offload::tier() {
                ::engine::gpu_offload::ModelTier::Lite => "Lite (single resident model)",
                ::engine::gpu_offload::ModelTier::Mid => "Mid",
                ::engine::gpu_offload::ModelTier::Full => "Full (per-specialist split)",
            };
            let vram = ::engine::gpu_offload::detect_vram_gb()
                .map(|v| format!(" · {v:.1} GB VRAM detected"))
                .unwrap_or_default();
            div()
                .flex()
                .flex_col()
                .gap_4()
                .child(
                    div()
                        .child(
                            div()
                                .text_base()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_primary)
                                .child("APEX INTELLIGENCE ENGINES"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.text_muted)
                                .mt_0p5()
                                .child(format!(
                                    "Model tier: {tier_label}{vram}. Defaults are tier-aware; overrides are persisted and pushed to the live orchestrator."
                                )),
                        ),
                )
                // Quick Setup Card
                .child(
                    div()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_subtle)
                                .mb_2()
                                .child("QUICK SETUP"),
                        )
                        .child(
                            div()
                                .px_4()
                                .py_1p5()
                                .rounded(px(4.0))
                                .bg(rgba(0x22c55e26))
                                .border_1()
                                .border_color(rgba(0x22c55e4d))
                                .cursor_pointer()
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _e, _w, cx| {
                                        let engines = [
                                            "architect",
                                            "threat",
                                            "perf",
                                            "self_improve",
                                            "explainer",
                                            "multi_system",
                                        ];
                                        let apex = this
                                            .state
                                            .ensure_services()
                                            .state
                                            .ai
                                            .apex
                                            .clone();
                                        for e in engines {
                                            this.state
                                                .settings.apex_engine_models
                                                .insert(e.to_string(), "qwen3.5:4b".to_string());
                                        }
                                        this.state.save_preferences();
                                        std::thread::spawn(move || {
                                            let rt = tokio::runtime::Builder::new_current_thread()
                                                .enable_all()
                                                .build();
                                            if let Ok(rt) = rt {
                                                for e in engines {
                                                    rt.block_on(
                                                        apex.set_engine_model(e, "qwen3.5:4b"),
                                                    );
                                                }
                                            }
                                        });
                                        this.state.toast_manager.push_success(
                                            "All APEX engines set to qwen3.5:4b (local)",
                                        );
                                        cx.notify();
                                    }),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme.status_green)
                                        .child("Auto-Downgrade to qwen3.5:4b (Local)"),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.text_muted)
                                .mt_1p5()
                                .child("Sets all APEX engines to qwen3.5:4b for offline / low-VRAM development"),
                        ),
                )
                // Per-Engine Models
                .child(
                    div()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_subtle)
                                .mb_1()
                                .child("PER-ENGINE MODELS"),
                        )
                        .children(engines.into_iter().map(|(key, label, desc)| {
                            let current = state
                                .settings.apex_engine_models
                                .get(key)
                                .cloned()
                                .unwrap_or_else(|| {
                                    ::engine::gpu_offload::apex_model(key).to_string()
                                });
                            render_apex_engine_row(key, label, desc, &current, theme, cx)
                        })),
                )
                .into_any_element()
        }
    }
}

/// One APEX engine row: current model (override or tier default) plus a pill
/// per candidate. Selecting a pill persists the override and pushes it to the
/// live ApexOrchestrator via `set_engine_model`.
fn render_apex_engine_row(
    engine_key: &'static str,
    label: &'static str,
    desc: &'static str,
    current: &str,
    theme: &crate::theme::Theme,
    cx: &mut Context<HadesAppView>,
) -> AnyElement {
    const CANDIDATES: [&str; 5] = [
        "qwen3.5:4b",
        "qwen3.5:7b",
        "qwen3.5:12b",
        "deepseek-r1:8b",
        "deepseek-coder:6.7b",
    ];
    let mut pills = div().flex().flex_row().flex_wrap().gap_1();
    for cand in CANDIDATES {
        let is_sel = current == cand;
        pills = pills.child(pill_button(cand, is_sel, theme, move |this, _w, cx| {
            this.state
                .settings.apex_engine_models
                .insert(engine_key.to_string(), cand.to_string());
            this.state.save_preferences();
            let apex = this.state.ensure_services().state.ai.apex.clone();
            let key = engine_key.to_string();
            let model = cand.to_string();
            std::thread::spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build();
                if let Ok(rt) = rt {
                    rt.block_on(apex.set_engine_model(&key, &model));
                }
            });
            cx.notify();
        }, cx));
    }
    render_clean_row(label, desc, pills, theme).into_any_element()
}

// ─────────────────────────────────────────────────────────────────────────────
// REUSABLE SETTING CARD HELPERS
// ─────────────────────────────────────────────────────────────────────────────
fn render_clean_row(
    label: &str,
    description: &str,
    control: impl IntoElement,
    theme: &crate::theme::Theme,
) -> impl IntoElement {
    div()
        .flex()
        .flex_row()
        .items_start()
        .justify_between()
        .gap_4()
        .py_3()
        .border_b_1()
        .border_color(rgba(0xffffff0a))
        .child(
            div()
                .flex_1()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text_primary)
                        .child(label.to_string()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_muted)
                        .mt_0p5()
                        .child(description.to_string()),
                ),
        )
        .child(div().flex_shrink_0().child(control))
}

fn section_header(title: &'static str, theme: &crate::theme::Theme) -> AnyElement {
    div()
        .pb_1()
        .border_b_1()
        .border_color(theme.border_subtle)
        .text_xs()
        .font_weight(FontWeight::BOLD)
        .text_color(theme.accent)
        .child(title)
        .into_any_element()
}

fn render_api_key_card(
    title: &'static str,
    description: &'static str,
    provider_id: &'static str,
    key_value: &str,
    theme: &crate::theme::Theme,
    cx: &mut Context<HadesAppView>,
) -> AnyElement {
    let has_key = !key_value.trim().is_empty();
    let masked_preview = if has_key {
        let trimmed = key_value.trim();
        let tail_len = trimmed.len().min(4);
        let tail = &trimmed[trimmed.len() - tail_len..];
        format!("● Configured (...{})", tail)
    } else {
        "○ Not Configured".to_string()
    };

    let p_id_paste = provider_id.to_string();
    let p_id_clear = provider_id.to_string();

    div()
        .flex()
        .flex_col()
        .gap_1p5()
        .p_3()
        .rounded(px(6.0))
        .bg(theme.bg_card)
        .border_1()
        .border_color(theme.border_subtle)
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
                        .gap_2()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_primary)
                                .child(title),
                        )
                        .child(
                            div()
                                .px_1p5()
                                .py_0p5()
                                .rounded(px(3.0))
                                .bg(theme.bg_raised)
                                .text_xs()
                                .text_color(theme.text_subtle)
                                .child("Provider"),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .px_2p5()
                                .py_0p5()
                                .rounded(px(4.0))
                                .bg(if has_key { rgba(0x22c55e18) } else { rgba(0xffffff0d) })
                                .text_xs()
                                .text_color(if has_key { theme.status_green } else { theme.text_muted })
                                .child(masked_preview),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.0))
                                .bg(rgb(0x388bfd))
                                .text_color(rgb(0xffffff))
                                .text_xs()
                                .cursor_pointer()
                                .hover(|s| s.opacity(0.85))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _event, _window, cx| {
                                        if let Some(item) = cx.read_from_clipboard() {
                                            if let Some(text) = item.text() {
                                                this.state.set_and_save_api_key(&p_id_paste, text);
                                                // Re-list that provider's models so the
                                                // picker reflects the newly keyed cloud.
                                                this.refresh_byok_models(_window, cx);
                                                cx.notify();
                                            }
                                        }
                                    }),
                                )
                                .child(if has_key { "Update (Paste)" } else { "Paste from Clipboard" }),
                        )
                        .children(has_key.then(|| {
                            div()
                                .flex()
                                .items_center()
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.0))
                                .bg(rgba(0xef444422))
                                .text_color(rgb(0xef4444))
                                .text_xs()
                                .cursor_pointer()
                                .hover(|s| s.opacity(0.85))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _event, _window, cx| {
                                        this.state.remove_and_save_api_key(&p_id_clear);
                                        this.refresh_byok_models(_window, cx);
                                        cx.notify();
                                    }),
                                )
                                .child("Clear")
                        })),
                ),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.text_muted)
                .child(description),
        )
        .into_any_element()
}

fn render_setting_card(
    title: &'static str,
    description: &'static str,
    category: &'static str,
    control: impl IntoElement,
    theme: &crate::theme::Theme,
) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap_1p5()
        .p_3()
        .rounded(px(6.0))
        .bg(theme.bg_card)
        .border_1()
        .border_color(theme.border_subtle)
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
                        .gap_2()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_primary)
                                .child(title),
                        )
                        .child(
                            div()
                                .px_1p5()
                                .py_0p5()
                                .rounded(px(3.0))
                                .bg(theme.bg_raised)
                                .text_xs()
                                .text_color(theme.text_subtle)
                                .child(category),
                        ),
                )
                .child(control),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.text_muted)
                .child(description),
        )
        .into_any_element()
}

fn render_toggle_card(
    title: &'static str,
    description: &'static str,
    category: &'static str,
    is_on: bool,
    on_toggle: impl Fn(&mut HadesAppView, &mut Window, &mut Context<HadesAppView>) + 'static,
    theme: &crate::theme::Theme,
    cx: &mut Context<HadesAppView>,
) -> AnyElement {
    let toggle_button = div()
        .flex()
        .items_center()
        .gap_1()
        .px_2p5()
        .py_1()
        .rounded(px(5.0))
        .cursor_pointer()
        .bg(if is_on {
            rgba(0x22c55e20)
        } else {
            theme.bg_raised
        })
        .border_1()
        .border_color(if is_on {
            theme.status_green
        } else {
            theme.border_subtle
        })
        .text_xs()
        .font_weight(FontWeight::BOLD)
        .text_color(if is_on {
            theme.status_green
        } else {
            theme.text_subtle
        })
        .hover(|s| s.bg(theme.bg_hover))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _e, w, cx| {
                on_toggle(this, w, cx);
            }),
        )
        .child(if is_on { "✓ Enabled" } else { "○ Disabled" });

    render_setting_card(title, description, category, toggle_button, theme)
}

fn pill_button(
    label: &str,
    is_selected: bool,
    theme: &crate::theme::Theme,
    on_click: impl Fn(&mut HadesAppView, &mut Window, &mut Context<HadesAppView>) + 'static,
    cx: &mut Context<HadesAppView>,
) -> AnyElement {
    div()
        .px_2p5()
        .py_1()
        .rounded(px(4.0))
        .cursor_pointer()
        .bg(if is_selected {
            theme.bg_raised
        } else {
            theme.bg_titlebar
        })
        .border_1()
        .border_color(if is_selected {
            theme.accent
        } else {
            theme.border_subtle
        })
        .text_xs()
        .font_weight(if is_selected {
            FontWeight::BOLD
        } else {
            FontWeight::NORMAL
        })
        .text_color(if is_selected {
            theme.text_primary
        } else {
            theme.text_muted
        })
        .hover(|s| s.bg(theme.bg_hover))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _e, w, cx| {
                on_click(this, w, cx);
            }),
        )
        .child(label.to_string())
        .into_any_element()
}

pub struct SettingsPanel;

impl crate::panels::traits::WorkbenchPanel for SettingsPanel {
    fn id(&self) -> &'static str {
        "settings"
    }

    fn title(&self) -> &'static str {
        "SETTINGS"
    }

    fn icon(&self) -> IconName {
        IconName::Settings
    }

    fn render(&self, state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> AnyElement {
        render_settings_panel(state, cx).into_any_element()
    }
}
