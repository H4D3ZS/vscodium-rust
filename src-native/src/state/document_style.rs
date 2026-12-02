//! Apply EditorConfig to an open file and its saved representation.

use super::editor::OpenTab;
use crate::editor::{editorconfig::EditorConfig, LspPosition, LspRange, LspTextEdit};
use std::{
    fs::{self, File},
    io::{self, Write},
    path::Path,
};

#[cfg(unix)]
use std::os::unix::fs::MetadataExt;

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
        write_document_bytes(path, bytes, create_new)?;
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

fn write_document_bytes(path: &Path, bytes: &[u8], create_new: bool) -> io::Result<()> {
    let (target, existing) = if create_new {
        (path.to_path_buf(), None)
    } else {
        match path.symlink_metadata() {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                let target = path.canonicalize()?;
                let metadata = target.metadata()?;
                (target, Some(metadata))
            }
            Ok(metadata) => (path.to_path_buf(), Some(metadata)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => (path.to_path_buf(), None),
            Err(error) => return Err(error),
        }
    };
    if let Some(metadata) = &existing {
        if !metadata.is_file() {
            return Err(io::Error::other("can only save a regular file"));
        }
        // Check write access without truncating the existing file.
        let file = File::options().write(true).open(&target)?;
        #[cfg(unix)]
        if metadata.nlink() > 1 {
            // Replacing this inode would disconnect its other names.
            let mut file = file;
            file.write_all(bytes)?;
            file.set_len(bytes.len() as u64)?;
            return file.sync_all();
        }
        drop(file);
    }

    let directory = target
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut temporary = tempfile::NamedTempFile::new_in(directory)?;
    temporary.write_all(bytes)?;
    if let Some(metadata) = &existing {
        temporary
            .as_file()
            .set_permissions(metadata.permissions())?;
    }
    temporary.as_file().sync_all()?;
    let result = if existing.is_some() {
        temporary.persist(target)
    } else {
        temporary.persist_noclobber(target)
    };
    result.map(|_| ()).map_err(|error| error.error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn save_replaces_regular_target_and_preserves_symlink_and_permissions() {
        use std::os::unix::fs::{symlink, PermissionsExt};

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("file.txt");
        let link = dir.path().join("alias.txt");
        fs::write(&path, "saved text").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
        symlink("file.txt", &link).unwrap();
        let before = path.metadata().unwrap();
        let mut tab = OpenTab::new(
            link.to_string_lossy().into_owned(),
            "alias.txt".into(),
            "saved text".into(),
        );
        tab.model.set_cursor(0, 10);
        tab.insert_text(" 🦀");
        tab.save_to_disk().unwrap();

        assert!(link.is_symlink());
        assert_eq!(fs::read_to_string(&path).unwrap(), "saved text 🦀");
        let after = path.metadata().unwrap();
        assert_ne!(before.ino(), after.ino());
        assert_eq!(after.mode() & 0o777, 0o640);
        assert!(!tab.dirty);
    }

    #[cfg(unix)]
    #[test]
    fn save_preserves_hard_link_and_truncates_at_the_new_length() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("file.txt");
        let link = dir.path().join("alias.txt");
        fs::write(&path, "longer original").unwrap();
        fs::hard_link(&path, &link).unwrap();

        write_document_bytes(&path, "新".as_bytes(), false).unwrap();

        assert_eq!(fs::read_to_string(&link).unwrap(), "新");
        assert_eq!(
            path.metadata().unwrap().ino(),
            link.metadata().unwrap().ino()
        );
    }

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
