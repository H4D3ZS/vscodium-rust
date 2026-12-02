//! EditorConfig rules for the native editor, evaluated from the root toward the file.

use globset::GlobBuilder;
use std::path::Path;

const MAX_CONFIG_BYTES: u64 = 64 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EditorConfig {
    pub insert_spaces: Option<bool>,
    pub indent_size: Option<usize>,
    pub tab_width: Option<usize>,
    pub end_of_line: Option<LineEnding>,
    pub trim_trailing_whitespace: bool,
    pub insert_final_newline: bool,
    indent_size_is_tab: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineEnding {
    Lf,
    CrLf,
}

impl LineEnding {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lf => "\n",
            Self::CrLf => "\r\n",
        }
    }
}

impl EditorConfig {
    pub fn for_file(path: &Path) -> Self {
        let mut config = Self::default();
        // Do not resolve symlinks here. EditorConfig applies to the file as opened.
        let Ok(path) = std::path::absolute(path) else {
            return config;
        };
        let Some(parent) = path.parent() else {
            return config;
        };
        let mut files = Vec::new();
        for dir in parent.ancestors() {
            let Ok(text) = core_kit::read_text_capped(&dir.join(".editorconfig"), MAX_CONFIG_BYTES)
            else {
                continue;
            };
            let Ok(relative) = path.strip_prefix(dir) else {
                continue;
            };
            let Some(file_name) = relative.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            // Normalize native separators without treating a Unix backslash in a filename
            // as a directory separator.
            let relative = relative
                .iter()
                .map(|part| part.to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            let properties = matching_properties(&text, &relative, file_name);
            let root = properties.0;
            files.push(properties.1);
            if root {
                break;
            }
        }
        for properties in files.into_iter().rev() {
            for (key, value) in properties {
                config.set(&key, &value);
            }
        }
        config
    }

    pub fn indentation_width(self, fallback: usize) -> usize {
        if self.indent_size_is_tab {
            self.tab_width.unwrap_or(fallback)
        } else {
            self.indent_size.or(self.tab_width).unwrap_or(fallback)
        }
    }

    pub fn needs_save_normalization(self) -> bool {
        self.end_of_line.is_some() || self.trim_trailing_whitespace || self.insert_final_newline
    }

    pub fn normalize_for_save(self, text: &str, active_row: Option<usize>) -> String {
        let mut out = String::with_capacity(text.len());
        let mut preferred_ending = self.end_of_line;
        for (row, line) in text.split_inclusive('\n').enumerate() {
            let (line, ending) = if let Some(line) = line.strip_suffix("\r\n") {
                (line, Some(LineEnding::CrLf))
            } else if let Some(line) = line.strip_suffix('\n') {
                (line, Some(LineEnding::Lf))
            } else {
                (line, None)
            };
            if self.trim_trailing_whitespace && active_row != Some(row) {
                out.push_str(line.trim_end_matches(|c: char| c.is_whitespace() || c == '\u{feff}'));
            } else {
                out.push_str(line);
            }
            if let Some(ending) = ending {
                out.push_str(self.end_of_line.unwrap_or(ending).as_str());
                preferred_ending = preferred_ending.or(Some(ending));
            }
        }
        if self.insert_final_newline
            && !out
                .rsplit('\n')
                .next()
                .unwrap_or_default()
                .trim()
                .is_empty()
        {
            out.push_str(preferred_ending.unwrap_or(LineEnding::Lf).as_str());
        }
        out
    }

    fn set(&mut self, key: &str, value: &str) {
        match key {
            "indent_style" => match value {
                "space" => self.insert_spaces = Some(true),
                "tab" => self.insert_spaces = Some(false),
                "unset" => self.insert_spaces = None,
                _ => {}
            },
            "indent_size" => match value {
                "tab" | "unset" => {
                    self.indent_size = None;
                    self.indent_size_is_tab = value == "tab";
                }
                value => {
                    if let Some(size) = width(value) {
                        self.indent_size = Some(size);
                        self.indent_size_is_tab = false;
                    }
                }
            },
            "tab_width" => {
                if value == "unset" {
                    self.tab_width = None;
                } else if let Some(size) = width(value) {
                    self.tab_width = Some(size);
                }
            }
            "end_of_line" => match value {
                "lf" => self.end_of_line = Some(LineEnding::Lf),
                "crlf" => self.end_of_line = Some(LineEnding::CrLf),
                "unset" => self.end_of_line = None,
                _ => {}
            },
            "trim_trailing_whitespace" if matches!(value, "true" | "false" | "unset") => {
                self.trim_trailing_whitespace = value == "true";
            }
            "insert_final_newline" if matches!(value, "true" | "false" | "unset") => {
                self.insert_final_newline = value == "true";
            }
            _ => {}
        }
    }
}

fn width(value: &str) -> Option<usize> {
    value
        .parse::<usize>()
        .ok()
        .filter(|size| (1..=256).contains(size))
}

fn matching_properties(
    text: &str,
    relative: &str,
    file_name: &str,
) -> (bool, Vec<(String, String)>) {
    let mut in_section = false;
    let mut matched = false;
    let mut root = false;
    let mut properties = Vec::new();
    for line in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if line.is_empty() || line.starts_with(['#', ';']) {
            continue;
        }
        if let Some(pattern) = line
            .strip_prefix('[')
            .and_then(|line| line.strip_suffix(']'))
        {
            in_section = true;
            matched = matches_path(pattern, relative, file_name);
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim().to_ascii_lowercase();
        let value = value.trim().to_ascii_lowercase();
        if !in_section && key == "root" {
            root = value == "true";
        } else if matched {
            properties.push((key, value));
        }
    }
    (root, properties)
}

fn matches_path(pattern: &str, relative: &str, file_name: &str) -> bool {
    let (pattern, path) = if let Some(pattern) = pattern.strip_prefix('/') {
        (pattern, relative)
    } else if pattern.contains('/') {
        (pattern, relative)
    } else {
        (pattern, file_name)
    };
    GlobBuilder::new(pattern)
        .literal_separator(true)
        .backslash_escape(true)
        .build()
        .is_ok_and(|glob| glob.compile_matcher().is_match(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_nested_overrides_relative_patterns_and_unset() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("project");
        let child = root.join("src/lib");
        std::fs::create_dir_all(&child).unwrap();
        std::fs::write(dir.path().join(".editorconfig"), "[*]\ntab_width = 12\n").unwrap();
        std::fs::write(root.join(".editorconfig"), "\u{feff}ROOT = TRUE\n[*.{rs,toml}]\nindent_style = space\nindent_size = 4\n[**/lib/*.rs]\nindent_size = 6\nend_of_line = crlf\n").unwrap();
        std::fs::write(root.join("src/.editorconfig"), "[lib/*.rs]\nindent_style = tab\nindent_size = tab\ntab_width = 8\nend_of_line = unset\n").unwrap();
        let config = EditorConfig::for_file(&child.join("main.rs"));
        assert_eq!(config.insert_spaces, Some(false));
        assert_eq!(config.indentation_width(2), 8);
        assert_eq!(config.end_of_line, None);
        let config = EditorConfig::for_file(&root.join("Cargo.toml"));
        assert_eq!(config.indentation_width(2), 4);
        assert_eq!(config.tab_width, None);
    }

    #[test]
    fn save_normalization_keeps_empty_files_and_preserves_eol_by_default() {
        let mut config = EditorConfig {
            insert_final_newline: true,
            trim_trailing_whitespace: true,
            ..Default::default()
        };
        assert_eq!(
            config.normalize_for_save("alpha  \r\nbeta\t", None),
            "alpha\r\nbeta\r\n"
        );
        assert_eq!(config.normalize_for_save("", None), "");
        assert_eq!(config.normalize_for_save(" \t", None), "");
        assert_eq!(
            config.normalize_for_save("alpha \nbeta ", Some(1)),
            "alpha\nbeta \n"
        );
        config.end_of_line = Some(LineEnding::Lf);
        assert_eq!(
            config.normalize_for_save("alpha \r\nbeta\r\n", None),
            "alpha\nbeta\n"
        );
    }
}
