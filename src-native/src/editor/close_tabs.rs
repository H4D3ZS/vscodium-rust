use crate::editor::DocumentRevision;
use crate::state::editor::OpenTab;
use crate::state::EditorState;
use crate::HadesAppView;
use gpui_kit::gpui::{Context, PromptButton, PromptLevel, Window};
use std::path::PathBuf;

struct CloseTarget {
    path: String,
    revision: DocumentRevision,
    secondary: bool,
}

impl CloseTarget {
    fn new(tab: &OpenTab, secondary: bool) -> Self {
        Self {
            path: tab.path.clone(),
            revision: tab.model.buffer.revision(),
            secondary,
        }
    }

    fn index(&self, editor: &EditorState) -> Option<usize> {
        self.tabs(editor)
            .iter()
            .position(|tab| tab.path == self.path && tab.model.buffer.revision() == self.revision)
    }

    fn tabs<'a>(&self, editor: &'a EditorState) -> &'a [OpenTab] {
        if self.secondary {
            &editor.secondary_tabs
        } else {
            &editor.tabs
        }
    }
}

impl HadesAppView {
    pub(crate) fn request_close_tabs(
        &mut self,
        indices: impl IntoIterator<Item = usize>,
        secondary: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.close_prompt_active {
            return;
        }
        let tabs = if secondary {
            &self.state.editor.secondary_tabs
        } else {
            &self.state.editor.tabs
        };
        let targets: Vec<_> = indices
            .into_iter()
            .filter_map(|index| tabs.get(index))
            .map(|tab| CloseTarget::new(tab, secondary))
            .collect();
        if targets.is_empty() {
            return;
        }
        self.close_prompt_active = true;
        cx.spawn_in(window, async move |view, cx| {
            for target in targets {
                let prompt = view.update_in(cx, |app, window, cx| {
                    let index = target.index(&app.state.editor)?;
                    let tab = &target.tabs(&app.state.editor)[index];
                    Some(tab.dirty.then(|| {
                        window.prompt(
                            PromptLevel::Warning,
                            &format!("Save changes to {}?", tab.title),
                            Some("Unsaved changes will be lost if you close without saving."),
                            &[
                                PromptButton::ok("Save"),
                                PromptButton::new("Don't Save"),
                                PromptButton::cancel("Cancel"),
                            ],
                            cx,
                        )
                    }))
                });
                let Ok(Some(prompt)) = prompt else { break };
                let save = match prompt {
                    Some(answer) => match answer.await {
                        Ok(0) => true,
                        Ok(1) => false,
                        _ => break,
                    },
                    None => false,
                };
                let new_path = if save && target.path.starts_with("untitled://") {
                    let Ok(picker) = view.update_in(cx, |app, _, cx| {
                        cx.prompt_for_new_path(&app.state.workspace_or_home(), None)
                    }) else {
                        break;
                    };
                    match picker.await {
                        Ok(Ok(Some(path))) => Some(path),
                        Ok(Err(error)) => {
                            let _ = view.update_in(cx, |app, _, cx| {
                                app.state
                                    .toast_manager
                                    .push_error(&format!("Could not open Save As. {error}"));
                                cx.notify();
                            });
                            break;
                        }
                        _ => break,
                    }
                } else {
                    None
                };
                let closed = view.update_in(cx, |app, window, cx| {
                    app.finish_close_tab(&target, save, new_path, window, cx)
                });
                if !matches!(closed, Ok(true)) {
                    break;
                }
            }
            let _ = view.update_in(cx, |app, _, cx| {
                app.close_prompt_active = false;
                cx.notify();
            });
        })
        .detach();
    }

    fn finish_close_tab(
        &mut self,
        target: &CloseTarget,
        save: bool,
        new_path: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if save && new_path.is_none() {
            self.state.external_change(&target.path);
        }
        let Some(index) = target.index(&self.state.editor) else {
            self.state.toast_manager.push_warning(
                "The tab changed while closing. Close it again to review the current changes.",
            );
            return false;
        };
        if save {
            let tabs = if target.secondary {
                &mut self.state.editor.secondary_tabs
            } else {
                &mut self.state.editor.tabs
            };
            let tab = &mut tabs[index];
            let (title, result) = if let Some(path) = new_path {
                let result = tab.write_new_document(&path);
                if result.is_ok() {
                    tab.path = path.to_string_lossy().into_owned();
                    tab.title = path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned();
                }
                (tab.title.clone(), result)
            } else {
                super::file_commands::save_tab(tab, &self.state.lang.lsp)
            };
            if let Err(error) = result {
                self.state
                    .toast_manager
                    .push_error(&format!("Failed to save {title}. {error}"));
                return false;
            }
            self.state
                .toast_manager
                .push_success(&format!("Saved {title}"));
        }
        if target.secondary {
            self.state.close_secondary_tab(index);
        } else {
            self.state.close_tab(index);
        }
        let content = self
            .state
            .active_tab()
            .map(OpenTab::content)
            .unwrap_or_default();
        self.editor
            .update(cx, |editor, cx| editor.set_value(content, window, cx));
        cx.notify();
        true
    }

    pub(crate) fn request_close_split_editor(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let count = self.state.editor.secondary_tabs.len();
        if count == 0 {
            self.state.close_split_editor();
            cx.notify();
        } else {
            self.request_close_tabs(0..count, true, window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_target_follows_reordering_and_rejects_a_changed_revision() {
        let tab = OpenTab::new("a.rs".into(), "a.rs".into(), "old".into());
        let target = CloseTarget::new(&tab, false);
        let other = OpenTab::new("b.rs".into(), "b.rs".into(), "other".into());
        let mut editor = EditorState {
            tabs: vec![other, tab],
            ..Default::default()
        };
        assert_eq!(target.index(&editor), Some(1));
        editor.tabs.swap(0, 1);
        assert_eq!(target.index(&editor), Some(0));
        editor.tabs[0].insert_text("new");
        assert_eq!(target.index(&editor), None);
    }
}
