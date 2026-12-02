use crate::app_state::{FocusedPanel, OpenTab};
use crate::editor::engine::lsp::signature_help::SignatureHelp;
use crate::theme::Theme;
use crate::HadesAppView;
use gpui_kit::gpui::*;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Clone)]
pub(crate) struct EditorSignatureHelp {
    pane: usize,
    path: PathBuf,
    row: usize,
    help: SignatureHelp,
}

impl HadesAppView {
    pub(crate) fn dismiss_signature_help(&mut self, cx: &mut Context<Self>) {
        self.signature_help_task = None;
        if self.state.lang.signature_help.take().is_some() {
            cx.notify();
        }
    }

    pub(crate) fn request_signature_help(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.signature_help_task = None;
        let Some(client) = self.state.vsx.language_services.active_lsp.clone() else {
            return;
        };
        if !client.is_ready() || !client.supports_signature_help() {
            return;
        }
        let pane = self.state.editor.active_pane;
        let Some(tab) = self.state.active_tab() else {
            return;
        };
        let path = PathBuf::from(&tab.path);
        let (row, col) = (tab.cursor_row, tab.cursor_col);
        let revision = tab.model.buffer.revision();
        self.signature_help_task = Some(cx.spawn_in(window, async move |view, cx| {
            let is_current = |app: &HadesAppView, tab: &OpenTab| {
                app.state.layout.focused == FocusedPanel::Editor
                    && app.state.editor.active_pane == pane
                    && Path::new(&tab.path) == path
                    && tab.model.buffer.revision() == revision
                    && (tab.cursor_row, tab.cursor_col) == (row, col)
            };
            cx.background_executor()
                .timer(Duration::from_millis(120))
                .await;
            let snapshot = view
                .update_in(cx, |app, _, _| {
                    let tab = app.state.active_tab()?;
                    if !is_current(app, tab) {
                        return None;
                    }
                    let utf16_col = tab
                        .lines
                        .get(row)?
                        .chars()
                        .take(col)
                        .map(char::len_utf16)
                        .sum();
                    let change = tab
                        .lsp_dirty_at
                        .and_then(|_| client.reserve_change(&path))
                        .map(|ticket| (ticket, tab.content()));
                    Some((utf16_col, change))
                })
                .ok()
                .flatten();

            let mut popup = None;
            if let Some((utf16_col, change)) = snapshot {
                let request_path = path.clone();
                let result = cx
                    .background_executor()
                    .spawn(async move {
                        if let Some((ticket, text)) = change {
                            client
                                .did_change_if_current(&request_path, &text, ticket)
                                .ok()?;
                        }
                        client.request_signature_help(&request_path, row, utf16_col)
                    })
                    .await;
                popup = result.map(|help| EditorSignatureHelp {
                    pane,
                    path: path.clone(),
                    row,
                    help,
                });
            }

            let _ = view.update_in(cx, |app, _, cx| {
                app.signature_help_task = None;
                if app
                    .state
                    .active_tab()
                    .is_some_and(|tab| is_current(app, tab))
                {
                    app.state.lang.signature_help = popup;
                    cx.notify();
                }
            });
        }));
    }
}

impl EditorSignatureHelp {
    pub(crate) fn render(&self, tab: &OpenTab, pane: usize, theme: &Theme) -> Option<AnyElement> {
        if self.pane != pane
            || self.path != Path::new(&tab.path)
            || self.row != tab.cursor_row
            || self.row < tab.scroll_row
        {
            return None;
        }
        let highlight = self.help.active_parameter.clone().map(|range| {
            (
                range,
                HighlightStyle {
                    color: Some(theme.text_primary.into()),
                    font_weight: Some(FontWeight::BOLD),
                    ..Default::default()
                },
            )
        });
        let row = self.row - tab.scroll_row;
        let top = if row == 0 {
            27.0
        } else {
            row as f32 * 22.0 - 22.0
        };
        Some(
            div()
                .absolute()
                .top(px(top))
                .left(px(62.0))
                .right(px(28.0))
                .max_w(px(560.0))
                .px_2()
                .py_1()
                .bg(theme.bg_glass_card)
                .border_1()
                .border_color(theme.border_glass)
                .rounded(px(6.0))
                .shadow_lg()
                .font_family(crate::ui::fonts::EDITOR_FAMILY)
                .text_xs()
                .text_color(theme.text_muted)
                .truncate()
                .child(
                    StyledText::new(SharedString::from(self.help.label.clone()))
                        .with_highlights(highlight),
                )
                .into_any_element(),
        )
    }
}
