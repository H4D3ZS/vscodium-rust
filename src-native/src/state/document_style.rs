//! Apply EditorConfig to an open file and its saved representation.

use super::editor::OpenTab;
use crate::editor::{editorconfig::EditorConfig, LspPosition, LspRange, LspTextEdit};
use std::{
    io::{self, Write},
    path::Path,
};

impl OpenTab {
    pub(crate) fn configure_document(&mut self, fallback_width: usize) {
        let config = if self.path.contains("://") {
            EditorConfig::default()
        } else {
            EditorConfig::for_file(Path::new(&self.path))
        };
        self.model.tab_size = config.indentation_width(fallback_width);
        self.model.indent_with_spaces = config.insert_spaces;
        self.model.line_ending = config.end_of_line;
    }

    pub fn save_to_disk(&mut self) -> io::Result<()> {
        let path = self.path.clone();
        self.write_document(Path::new(&path))
    }

    pub(crate) fn auto_save_document(&mut self) -> io::Result<()> {
        let path = self.path.clone();
        self.write_document_with_active_row(Path::new(&path), Some(self.cursor_row), false)
    }

    pub(crate) fn write_document(&mut self, path: &Path) -> io::Result<()> {
        self.write_document_with_active_row(path, None, false)
    }

    pub(crate) fn write_new_document(&mut self, path: &Path) -> io::Result<()> {
        self.write_document_with_active_row(path, None, true)
    }

    fn write_document_with_active_row(
        &mut self,
        path: &Path,
        active_row: Option<usize>,
        create_new: bool,
    ) -> io::Result<()> {
        if self.conflict {
            return Err(io::Error::other("resolve the disk conflict before saving"));
        }
        let content = self.model.content();
        let config = EditorConfig::for_file(path);
        let normalized = config
            .needs_save_normalization()
            .then(|| config.normalize_for_save(&content, active_row));
        let bytes = normalized.as_deref().unwrap_or(&content).as_bytes();
        if create_new {
            let directory = path
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new("."));
            let mut temporary = tempfile::NamedTempFile::new_in(directory)?;
            temporary.write_all(bytes)?;
            temporary
                .persist_noclobber(path)
                .map_err(|error| error.error)?;
        } else {
            std::fs::write(path, bytes)?;
        }
        if let Some(normalized) = normalized.filter(|text| *text != content) {
            // Keep the buffer and saved-line baseline consistent with disk after a successful write.
            let end = self.model.buffer.line_count().saturating_sub(1);
            let character = self.model.buffer.line_len(end);
            self.model.apply_text_edits(&[LspTextEdit {
                range: LspRange {
                    start: LspPosition {
                        line: 0,
                        character: 0,
                    },
                    end: LspPosition {
                        line: end,
                        character,
                    },
                },
                new_text: normalized,
            }]);
            self.sync_from_model();
        }
        self.dirty = false;
        self.saved_lines = self.model.buffer.lines().to_vec();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saving_an_untitled_file_to_an_existing_path_keeps_both_versions() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("existing.txt");
        std::fs::write(&path, "on disk").unwrap();
        let mut tab = OpenTab::new_untitled("untitled-1");
        tab.insert_text("unsaved");
        assert_eq!(
            tab.write_new_document(&path).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert!(tab.dirty);
        assert_eq!(tab.content(), "unsaved");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "on disk");
    }

    #[test]
    fn editorconfig_applies_to_typing_save_and_undo() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(".editorconfig"),
            "root = true\n[*.txt]\nindent_style = tab\nindent_size = 2\nend_of_line = crlf\ntrim_trailing_whitespace = true\ninsert_final_newline = true\n",
        ).unwrap();
        let path = dir.path().join("note.txt");
        let mut tab = OpenTab::new(
            path.to_string_lossy().into_owned(),
            "note.txt".into(),
            "text ".into(),
        );
        tab.configure_document(4);
        assert_eq!(tab.model.tab_size, 2);
        tab.model.insert_tab();
        tab.sync_from_model();
        assert_eq!(tab.content(), "\ttext ");
        tab.save_to_disk().unwrap();
        assert_eq!(std::fs::read_to_string(path).unwrap(), "\ttext\r\n");
        assert_eq!(tab.content(), "\ttext\r\n");
        assert_eq!(tab.lines, tab.saved_lines);
        assert!(tab.undo());
        assert_eq!(tab.content(), "\ttext ");
        assert!(tab.dirty);
    }
}
