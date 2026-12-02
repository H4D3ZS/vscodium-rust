use crate::app_state::AutoSaveMode;
use crate::editor::{DocumentRevision, LspManager, LspTextEdit};
use crate::state::editor::OpenTab;
use crate::state::EditorState;
use crate::HadesAppView;
use gpui_kit::{Context, Window};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Clone, Copy)]
enum FormatIntent {
    Format,
    Save,
}

struct FormatTarget {
    path: PathBuf,
    revision: DocumentRevision,
    secondary: bool,
}

impl FormatTarget {
    fn new(tab: &OpenTab, secondary: bool) -> Self {
        Self {
            path: PathBuf::from(&tab.path),
            revision: tab.model.buffer.revision(),
            secondary,
        }
    }

    /// The result is valid after a focus change, but only for the original snapshot.
    fn tab<'a>(&self, editor: &'a mut EditorState) -> Option<&'a mut OpenTab> {
        let tabs = if self.secondary {
            &mut editor.secondary_tabs
        } else {
            &mut editor.tabs
        };
        tabs.iter_mut().find(|tab| {
            Path::new(&tab.path) == self.path && tab.model.buffer.revision() == self.revision
        })
    }
}

impl HadesAppView {
    pub fn save_active_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.state.active_tab() else {
            return;
        };
        if tab.is_untitled() {
            self.input_box
                .open_save_as("", self.state.workspace_save_dir());
            cx.notify();
        } else if tab.preview.is_some() {
            self.state.toast_manager.push_warning(&format!(
                "{} is a read-only preview and cannot be saved",
                tab.title
            ));
            cx.notify();
        } else if self.state.settings.format_on_save && !tab.conflict {
            self.start_document_format(FormatIntent::Save, window, cx);
        } else {
            let manager = self.state.lang.lsp.clone();
            let result = self
                .state
                .active_tab_mut()
                .map(|tab| save_tab(tab, &manager));
            if let Some((title, result)) = result {
                self.report_save(title, result);
                cx.notify();
            }
        }
    }

    pub fn save_current_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save_active_file(window, cx);
    }

    pub fn format_active_tab_async(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.start_document_format(FormatIntent::Format, window, cx);
    }

    fn start_document_format(
        &mut self,
        intent: FormatIntent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.state.active_tab().filter(|tab| tab.preview.is_none()) else {
            return;
        };
        let editor = &self.state.editor;
        let secondary =
            editor.is_split && editor.active_pane == 1 && editor.active_secondary_idx.is_some();
        let target = FormatTarget::new(tab, secondary);
        let path = target.path.clone();
        let content = tab.content();
        let tab_size = tab.model.tab_size;
        let insert_spaces = tab.model.insert_spaces();
        let registry = self.state.vsx.language_services.clone();

        let (tx, rx) = tokio::sync::oneshot::channel();
        std::thread::spawn(move || {
            let edits = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                registry.format_document(&path, &content, tab_size, insert_spaces)
            }))
            .ok()
            .flatten();
            let _ = tx.send(edits);
        });
        cx.spawn_in(window, async move |this, cx| {
            let edits = rx.await.ok().flatten().unwrap_or_default();
            let _ = this.update_in(cx, |app, _window, cx| {
                app.finish_document_format(target, intent, &edits);
                cx.notify();
            });
        })
        .detach();
    }

    fn finish_document_format(
        &mut self,
        target: FormatTarget,
        intent: FormatIntent,
        edits: &[LspTextEdit],
    ) {
        let Some(tab) = target.tab(&mut self.state.editor) else {
            let message = match intent {
                FormatIntent::Format => "Formatting skipped because the document changed or closed",
                FormatIntent::Save => "Save skipped because the document changed or closed",
            };
            self.state.toast_manager.push_warning(message);
            return;
        };

        let formatted = (!tab.conflict || matches!(intent, FormatIntent::Format))
            && tab.apply_formatting(edits);
        match intent {
            FormatIntent::Save => {
                let (title, result) = save_tab(tab, &self.state.lang.lsp);
                self.report_save(title, result);
            }
            FormatIntent::Format if formatted => {
                self.state.status_message = format!("Formatted {}", tab.title);
            }
            FormatIntent::Format => {}
        }
    }

    /// Auto-save (afterDelay): save the active tab ~1s after it first became
    /// dirty. Quiet by design — the status bar reports it, no toast, and no
    /// format-on-save (formatting stays tied to explicit saves so a burst of
    /// typing never rewrites the file under the caret every second).
    pub(crate) fn poll_auto_save(&mut self, cx: &mut Context<Self>) {
        let mode = self.state.settings.auto_save;
        let should_save = self
            .state
            .active_tab()
            .is_some_and(|t| t.dirty && !t.conflict && !t.is_untitled() && t.preview.is_none());
        if mode != AutoSaveMode::AfterDelay || !should_save {
            self.state.settings.auto_save_dirty_since_ms = None;
            return;
        }
        let now = chrono::Local::now().timestamp_millis() as u64;
        match self.state.settings.auto_save_dirty_since_ms {
            None => self.state.settings.auto_save_dirty_since_ms = Some(now),
            Some(since) => {
                if now.saturating_sub(since) >= 1000 {
                    self.state.settings.auto_save_dirty_since_ms = None;
                    let manager = self.state.lang.lsp.clone();
                    if let Some(tab) = self.state.active_tab_mut() {
                        let title = tab.title.clone();
                        if tab.auto_save_document().is_ok() {
                            notify_lsp_saved(tab, &manager);
                            self.state.status_message = format!("Auto-saved {title}");
                        }
                    }
                    cx.notify();
                }
            }
        }
    }

    fn report_save(&mut self, title: String, result: std::io::Result<()>) {
        match result {
            Ok(()) => self
                .state
                .toast_manager
                .push_success(&format!("Saved {title}")),
            Err(error) => self
                .state
                .toast_manager
                .push_error(&format!("Failed to save {title}: {error}")),
        }
    }
}

pub(super) fn save_tab(tab: &mut OpenTab, manager: &Mutex<LspManager>) -> (String, std::io::Result<()>) {
    let result = tab.save_to_disk();
    if result.is_ok() {
        notify_lsp_saved(tab, manager);
    }
    (tab.title.clone(), result)
}

fn notify_lsp_saved(tab: &mut OpenTab, manager: &Mutex<LspManager>) {
    if let Some(client) = manager
        .lock()
        .ok()
        .and_then(|lsp| lsp.client_for(&tab.model.language))
    {
        let _ = client.did_save(Path::new(&tab.path), &tab.content());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(path: &str) -> OpenTab {
        OpenTab::new(path.into(), path.into(), "fn demo() {}\n".into())
    }

    #[test]
    fn format_result_targets_original_tab_after_focus_switch() {
        let first = tab("first.rs");
        let target = FormatTarget::new(&first, false);
        let mut editor = EditorState {
            tabs: vec![first, tab("second.rs")],
            active_idx: Some(1),
            ..Default::default()
        };
        assert_eq!(target.tab(&mut editor).unwrap().path, "first.rs");
        assert_eq!(editor.active_idx, Some(1));
    }

    #[test]
    fn format_result_rejects_edited_and_reopened_documents() {
        let first = tab("first.rs");
        let target = FormatTarget::new(&first, false);
        let mut editor = EditorState {
            tabs: vec![first],
            ..Default::default()
        };
        editor.tabs[0].insert_char(' ');
        assert!(target.tab(&mut editor).is_none());
        editor.tabs[0] = tab("first.rs");
        assert!(target.tab(&mut editor).is_none());
    }

    #[test]
    fn format_result_does_not_fall_through_to_another_split() {
        let original = tab("first.rs");
        let target = FormatTarget::new(&original, true);
        let mut editor = EditorState {
            tabs: vec![original.clone()],
            secondary_tabs: vec![original],
            ..Default::default()
        };
        assert!(target.tab(&mut editor).is_some());
        editor.secondary_tabs.clear();
        assert!(target.tab(&mut editor).is_none());
    }
}
