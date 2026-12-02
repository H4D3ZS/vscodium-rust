use super::*;
use crate::editor::{DocumentRevision, FindDirection, FindOptions, FindPattern, Selection};

const FIND_VIEWPORT_ROWS: usize = 25;

#[derive(Clone, Default)]
pub struct FindState {
    pub open: bool,
    pub query: String,
    pub match_count: usize,
    pub case_sensitive: bool,
    pub regex: bool,
    pub whole_word: bool,
    pub replace: String,
    pub replace_mode: bool,
    compiled: Option<CompiledFind>,
    counted_revision: Option<DocumentRevision>,
    current_match: Option<(DocumentRevision, usize, Selection)>,
}

#[derive(Clone)]
struct CompiledFind {
    query: String,
    options: FindOptions,
    pattern: Option<FindPattern>,
}

impl FindState {
    fn compile_if_changed(&mut self) {
        let options = FindOptions {
            case_sensitive: self.case_sensitive,
            whole_word: self.whole_word,
            is_regex: self.regex,
        };
        if self
            .compiled
            .as_ref()
            .is_some_and(|cached| cached.query == self.query && cached.options == options)
        {
            return;
        }

        self.compiled = Some(CompiledFind {
            query: self.query.clone(),
            pattern: FindPattern::new(&self.query, &options),
            options,
        });
        self.counted_revision = None;
        self.current_match = None;
        self.match_count = 0;
    }

    fn pattern(&self) -> Option<&FindPattern> {
        self.compiled.as_ref()?.pattern.as_ref()
    }

    pub(crate) fn invalid_regex(&self) -> bool {
        self.regex && !self.query.is_empty() && self.pattern().is_none()
    }
}

fn editable_document(tab: &OpenTab) -> bool {
    !tab.is_settings && tab.preview.is_none() && !tab.path.starts_with("canvas://")
}

impl HadesNativeState {
    pub(crate) fn can_find_in_active_document(&self) -> bool {
        self.active_tab().is_some_and(editable_document)
    }

    pub fn toggle_find_bar(&mut self) {
        self.find.open = !self.find.open;
        if self.find.open {
            self.find.current_match = None;
            self.update_find_matches();
        }
    }

    pub fn update_find_matches(&mut self) {
        self.find.compile_if_changed();
        let tab = self.active_tab().filter(|tab| editable_document(tab));
        let revision = tab.map(|tab| tab.model.buffer.revision());
        if revision == self.find.counted_revision {
            return;
        }
        self.find.match_count = tab
            .zip(self.find.pattern())
            .map_or(0, |(tab, pattern)| pattern.count(&tab.lines));
        self.find.counted_revision = revision;
        self.find.current_match = None;
    }

    pub fn find_next(&mut self) {
        self.navigate_find(false);
    }

    pub fn find_prev(&mut self) {
        self.navigate_find(true);
    }

    fn navigate_find(&mut self, backwards: bool) {
        self.update_find_matches();
        let Some(tab) = self.active_tab().filter(|tab| editable_document(tab)) else {
            return;
        };
        let Some(pattern) = self.find.pattern() else {
            return;
        };
        let revision = tab.model.buffer.revision();
        let pane = self.editor.active_pane;
        let current = tab.model.cursors.primary;
        let direction = if backwards {
            FindDirection::Previous
        } else {
            FindDirection::Next {
                include_current: self.find.current_match != Some((revision, pane, current)),
            }
        };
        let Some(hit) = pattern.locate(&tab.lines, current.start(), direction) else {
            return;
        };
        if let Some(tab) = self.active_tab_mut() {
            tab.model.scroll_to(tab.scroll_row);
            tab.model.select_find_match(hit, FIND_VIEWPORT_ROWS);
            tab.sync_from_model();
        }
        self.find.current_match = Some((revision, pane, hit));
    }

    pub fn replace_next(&mut self) {
        let edit = self.plan_find_replacement(false);
        if let Some(edit) = edit {
            if !self.commit_find_replacement(edit, true) {
                self.find_next();
            }
        }
    }

    pub fn replace_all(&mut self) {
        if let Some(edit) = self.plan_find_replacement(true) {
            let count = edit.count;
            if self.commit_find_replacement(edit, false) {
                self.toast_manager
                    .push_success(&format!("Replaced {count} occurrences"));
            }
        }
    }

    fn plan_find_replacement(&mut self, all: bool) -> Option<crate::editor::FindEdit> {
        self.update_find_matches();
        let tab = self.active_tab().filter(|tab| editable_document(tab))?;
        let pattern = self.find.pattern()?;
        if all {
            return pattern.replacements(&tab.lines, &self.find.replace);
        }
        let hit = pattern.locate(
            &tab.lines,
            tab.model.cursors.primary.start(),
            FindDirection::Next {
                include_current: true,
            },
        )?;
        pattern.replacement_at(&tab.lines, hit, &self.find.replace)
    }

    fn commit_find_replacement(&mut self, edit: crate::editor::FindEdit, move_caret: bool) -> bool {
        let Some(tab) = self.active_tab_mut() else {
            return false;
        };
        if !tab.model.apply_find_edit(edit, move_caret) {
            return false;
        }
        tab.model.scroll_to(tab.scroll_row);
        if move_caret {
            tab.model.ensure_cursor_visible(FIND_VIEWPORT_ROWS);
        }
        tab.sync_from_model();
        tab.dirty = tab.lines != tab.saved_lines;
        self.update_find_matches();
        true
    }
}
