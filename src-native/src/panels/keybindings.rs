use crate::app_state::{FocusedPanel, HadesNativeState};
use crate::panels::traits::{AuxiliaryTab, WorkbenchPanel};
use crate::theme::Theme;
use crate::ui::icons::{icon_12, ui_icon, IconName};
use crate::HadesAppView;
use gpui_kit::gpui::*;

#[derive(Clone, Debug)]
pub struct KeybindingItem {
    pub id: String,
    pub command: String,
    pub title: String,
    pub category: String,
    pub key: String,
}

#[derive(Clone, Debug)]
pub struct KeybindingsState {
    pub filter_query: String,
    pub selected_category: Option<String>,
    pub items: Vec<KeybindingItem>,
}

impl Default for KeybindingsState {
    fn default() -> Self {
        Self::new()
    }
}

impl KeybindingsState {
    pub fn new() -> Self {
        let items = Self::default_catalog();
        Self {
            filter_query: String::new(),
            selected_category: None,
            items,
        }
    }

    /// Builds the catalog from the live command registry, so every row is a real
    /// command with the shortcut it is actually bound to.
    pub fn default_catalog() -> Vec<KeybindingItem> {
        crate::commands::CommandRegistry::new()
            .all()
            .iter()
            .map(|cmd| KeybindingItem {
                id: cmd.id.to_string(),
                command: cmd.id.to_string(),
                title: cmd.title.to_string(),
                category: cmd.category.to_string(),
                key: cmd
                    .shortcut
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| "Not bound".to_string()),
            })
            .collect()
    }


    pub fn categories(&self) -> Vec<String> {
        let mut cats = vec!["All".to_string()];
        let mut seen: Vec<String> = Vec::new();
        for item in &self.items {
            if !seen.contains(&item.category) {
                seen.push(item.category.clone());
            }
        }
        seen.sort();
        cats.extend(seen);
        cats
    }

    pub fn filtered_items(&self) -> Vec<&KeybindingItem> {
        let query = self.filter_query.trim().to_lowercase();
        self.items
            .iter()
            .filter(|item| {
                if let Some(cat) = &self.selected_category {
                    if cat != "All" && &item.category != cat {
                        return false;
                    }
                }
                if query.is_empty() {
                    return true;
                }
                item.title.to_lowercase().contains(&query)
                    || item.command.to_lowercase().contains(&query)
                    || item.key.to_lowercase().contains(&query)
                    || item.category.to_lowercase().contains(&query)
            })
            .collect()
    }
}

pub struct KeybindingsPanel;

impl WorkbenchPanel for KeybindingsPanel {
    fn id(&self) -> &'static str {
        "keybindings"
    }

    fn title(&self) -> &'static str {
        "Keyboard Shortcuts"
    }

    fn icon(&self) -> IconName {
        IconName::Sparkles
    }

    fn render(&self, state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> AnyElement {
        render_keybindings_panel(state, cx).into_any_element()
    }
}

impl AuxiliaryTab for KeybindingsPanel {
    fn id(&self) -> &'static str {
        "keybindings"
    }

    fn title(&self) -> &'static str {
        "Shortcuts"
    }

    fn icon(&self) -> IconName {
        IconName::Sparkles
    }

    fn render(&self, state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> AnyElement {
        render_keybindings_panel(state, cx).into_any_element()
    }
}

pub fn render_keybindings_panel(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;
    let filtered_items = state.keybindings.filtered_items();
    let total_count = state.keybindings.items.len();
    let bound_count = state
        .keybindings
        .items
        .iter()
        .filter(|i| i.key != "Not bound")
        .count();

    div()
        .flex()
        .flex_col()
        .size_full()
        .bg(theme.bg_sidebar)
        // ── Top Header Bar ───────────────────────────────────────────────────
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .h(px(40.0))
                .px_4()
                .border_b_1()
                .border_color(theme.border_subtle)
                .bg(theme.bg_panel)
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(ui_icon(IconName::Keyboard, 14.0, theme.accent))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_primary)
                                .child("KEYBOARD SHORTCUTS"),
                        )
                        .child(
                            div()
                                .px_2()
                                .py_0p5()
                                .rounded(px(3.0))
                                .bg(theme.bg_raised)
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.accent)
                                .child(format!("{bound_count}/{total_count} bound")),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_subtle)
                        .child("Read-only: shortcuts come from the command registry"),
                ),
        )
        // ── Search Filter & Category Chips ───────────────────────────────────
        .child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .p_3()
                .border_b_1()
                .border_color(theme.border_subtle)
                .bg(theme.bg_app)
                // Search Input Box
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .h(px(28.0))
                        .px_3()
                        .bg(theme.bg_input)
                        .border_1()
                        .border_color(if state.text_capture == crate::app_state::TextFieldCapture::KeybindingsFilter {
                            theme.accent
                        } else {
                            theme.border_glass
                        })
                        .rounded(px(4.0))
                        .cursor_text()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _e, _w, cx| {
                                this.state.text_capture = crate::app_state::TextFieldCapture::KeybindingsFilter;
                                cx.notify();
                            }),
                        )
                        .child(ui_icon(IconName::Search, 12.0, theme.text_subtle))
                        .child(
                            div()
                                .flex_1()
                                .text_xs()
                                .text_color(if state.keybindings.filter_query.is_empty() {
                                    theme.text_subtle
                                } else {
                                    theme.text_primary
                                })
                                .child(if state.keybindings.filter_query.is_empty() {
                                    if state.text_capture == crate::app_state::TextFieldCapture::KeybindingsFilter {
                                        "Type to filter — Esc to leave"
                                    } else {
                                        "Click to type a filter"
                                    }
                                    .to_string()
                                } else {
                                    state.keybindings.filter_query.clone()
                                }),
                        )
                        .children((!state.keybindings.filter_query.is_empty()).then(|| {
                            div()
                                .p_0p5()
                                .rounded(px(2.0))
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.bg_hover))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _e, _w, cx| {
                                        this.state.keybindings.filter_query.clear();
                                        cx.notify();
                                    }),
                                )
                                .child(icon_12(IconName::X, theme.text_subtle))
                        })),
                )
                // Category Pills
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_1p5()
                        .overflow_x_hidden()
                        .children(state.keybindings.categories().into_iter().map(|cat| {
                            let is_active = match &state.keybindings.selected_category {
                                Some(c) => c == &cat,
                                None => cat == "All",
                            };
                            let cat_clone = cat.clone();
                            div()
                                .px_2()
                                .py_0p5()
                                .rounded(px(3.0))
                                .cursor_pointer()
                                .bg(if is_active {
                                    theme.accent
                                } else {
                                    theme.bg_raised
                                })
                                .text_xs()
                                .font_weight(if is_active {
                                    FontWeight::BOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(if is_active {
                                    rgb(0x0e1017)
                                } else {
                                    theme.text_muted
                                })
                                .hover(|s| if !is_active { s.bg(theme.bg_hover) } else { s })
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _e, _w, cx| {
                                        if cat_clone == "All" {
                                            this.state.keybindings.selected_category = None;
                                        } else {
                                            this.state.keybindings.selected_category =
                                                Some(cat_clone.clone());
                                        }
                                        cx.notify();
                                    }),
                                )
                                .child(cat)
                        })),
                ),
        )
        // ── Table Column Headers ─────────────────────────────────────────────
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .h(px(26.0))
                .px_4()
                .bg(theme.bg_raised)
                .border_b_1()
                .border_color(theme.border_subtle)
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(theme.text_subtle)
                .child(div().w(px(240.0)).child("COMMAND"))
                .child(div().w(px(200.0)).child("KEYBINDING"))
                .child(div().w(px(100.0)).child("CATEGORY"))
                .child(div().flex_1().child("COMMAND ID")),
        )
        // ── Scrollable Shortcut List ─────────────────────────────────────────
        .child(
            div()
                .id("keybindings_table_scroll")
                .flex()
                .flex_col()
                .flex_1()
                .overflow_y_scroll()
                .children(if filtered_items.is_empty() {
                    vec![div()
                        .p_8()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap_2()
                        .child(ui_icon(IconName::Search, 24.0, theme.text_subtle))
                        .child(
                            div()
                                .text_sm()
                                .text_color(theme.text_muted)
                                .child("No keybindings match the search query"),
                        )
                        .into_any_element()]
                } else {
                    filtered_items
                        .into_iter()
                        .map(|item| render_keybinding_row(item, theme))
                        .collect()
                }),
        )
}

fn render_keybinding_row(item: &KeybindingItem, theme: &Theme) -> AnyElement {
    let command_title = item.title.clone();
    let category = item.category.clone();
    let key = item.key.clone();

    let (cat_bg, cat_fg) = match category.as_str() {
        "Editor" => (rgba(0x38bdf820), rgb(0x38bdf8)),
        "File" => (rgba(0xa78bfa20), rgb(0xa78bfa)),
        "View" => (rgba(0x34d39920), rgb(0x34d399)),
        "Navigation" => (rgba(0xfbbf2420), rgb(0xfbbf24)),
        "Selection" => (rgba(0x60a5fa20), rgb(0x60a5fa)),
        "Terminal" => (rgba(0xf43f5e20), rgb(0xf43f5e)),
        "Debug" => (rgba(0xf8717120), rgb(0xf87171)),
        "AI" | "Agent" | "MCP" => (rgba(0xc084fc20), rgb(0xc084fc)),
        "Markdown" => (rgba(0x4ade8020), rgb(0x4ade80)),
        "Diff" => (rgba(0xfb923c20), rgb(0xfb923c)),
        "Git" => (rgba(0xf9731620), rgb(0xf97316)),
        "Security" => (rgba(0xef444420), rgb(0xef4444)),
        "Tasks" => (rgba(0x14b8a620), rgb(0x14b8a6)),
        "Preferences" => (rgba(0x94a3b820), rgb(0x94a3b8)),
        _ => (rgba(0x94a3b820), rgb(0x94a3b8)),
    };

    div()
            .flex()
            .flex_row()
            .items_center()
            .h(px(28.0))
            .px_4()
            .border_b_1()
            .border_color(rgba(0xffffff08))
            .hover(|s| s.bg(theme.bg_hover))
            // Command Name + ID
            .child(
                div()
                    .w(px(240.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .overflow_hidden()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.text_primary)
                            .font_weight(FontWeight::MEDIUM)
                            .overflow_hidden()
                            .child(command_title),
                    ),
            )
            // Keybinding Chords
            .child(
                div()
                    .w(px(200.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_1()
                    .children(if key.is_empty() {
                        vec![div()
                            .text_xs()
                            .text_color(theme.text_subtle)
                            .child("Unbound")
                            .into_any_element()]
                    } else {
                        render_key_chord_badges(&key, theme)
                    }),
            )
            // Category Badge
            .child(
                div().w(px(100.0)).child(
                    div()
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(2.0))
                        .bg(cat_bg)
                        .text_xs()
                        .text_color(cat_fg)
                        .font_weight(FontWeight::BOLD)
                        .child(category),
                ),
            )
            // Command ID
            .child(
                div()
                    .flex_1()
                    .text_xs()
                    .font_family("Consolas, monospace")
                    .text_color(theme.text_subtle)
                    .overflow_hidden()
                    .child(item.command.clone()),
            )
            .into_any_element()
}


fn render_key_chord_badges(chord: &str, theme: &Theme) -> Vec<AnyElement> {
    // Splits by spaces (for chord sequences like "Ctrl+K Ctrl+S") or shows single keys
    let sequences: Vec<&str> = chord.split(' ').collect();
    let mut elements = Vec::new();

    for (seq_idx, seq) in sequences.iter().enumerate() {
        if seq_idx > 0 {
            elements.push(
                div()
                    .text_xs()
                    .text_color(theme.text_subtle)
                    .child("then")
                    .into_any_element(),
            );
        }

        let parts: Vec<&str> = seq.split('+').collect();
        for (part_idx, part) in parts.iter().enumerate() {
            if part_idx > 0 {
                elements.push(
                    div()
                        .text_xs()
                        .text_color(theme.text_subtle)
                        .child("+")
                        .into_any_element(),
                );
            }

            elements.push(
                div()
                    .px_1p5()
                    .py_0p5()
                    .rounded(px(3.0))
                    .bg(theme.bg_raised)
                    .border_1()
                    .border_color(theme.border_glass)
                    .text_xs()
                    .font_family("Consolas, monospace")
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme.text_primary)
                    .child(part.to_string())
                    .into_any_element(),
            );
        }
    }

    elements
}

