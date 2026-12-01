//! Shared bounded file walk, line lookup and severity type for the static analyzers.

use serde::Serialize;
use std::path::Path;
use walkdir::WalkDir;

/// Largest file the analyzers will read (decompiled sources are small; this skips blobs).
pub const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;
/// Most files visited per scan.
pub const MAX_FILES: usize = 200_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Info,
    Low,
    Medium,
    High,
    Critical,
}

/// Call `f(relative_path, text)` for every searchable text file under `root` whose
/// extension (case-insensitive) is in `exts`. `root` may also be a single file.
pub fn for_each_text_file(root: &Path, exts: &[&str], mut f: impl FnMut(&str, &str)) {
    for entry in WalkDir::new(root)
        .into_iter()
        .filter_map(|e| e.ok())
        .take(MAX_FILES)
    {
        let path = entry.path();
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !entry.file_type().is_file() || !exts.contains(&ext.as_str()) {
            continue;
        }
        let Some(text) = core_kit::read_searchable_text(path, MAX_FILE_BYTES) else {
            continue;
        };
        let rel = path.strip_prefix(root).unwrap_or(path);
        let rel = if rel.as_os_str().is_empty() {
            path.file_name().map(Path::new).unwrap_or(path)
        } else {
            rel
        };
        f(&rel.to_string_lossy(), &text);
    }
}

/// `name="value"` attributes of an XML tag fragment; the `android:` prefix is dropped.
pub fn xml_attrs(tag: &str) -> std::collections::HashMap<String, String> {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re =
        RE.get_or_init(|| regex::Regex::new(r#"([\w:.\-]+)\s*=\s*"([^"]*)""#).expect("attr regex"));
    re.captures_iter(tag)
        .map(|c| {
            let k = c[1].strip_prefix("android:").unwrap_or(&c[1]).to_string();
            (k, c[2].to_string())
        })
        .collect()
}

/// 1-based line number of byte offset `pos` in `text`.
pub fn line_of(text: &str, pos: usize) -> usize {
    text.as_bytes()[..pos.min(text.len())]
        .iter()
        .filter(|b| **b == b'\n')
        .count()
        + 1
}

/// `s` clipped to at most `max` characters (char-boundary safe).
pub fn clip(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_numbers_are_one_based() {
        assert_eq!(line_of("a\nb\nc", 0), 1);
        assert_eq!(line_of("a\nb\nc", 4), 3);
        assert_eq!(line_of("a", 99), 1);
    }

    #[test]
    fn walk_filters_by_extension_and_handles_single_file() {
        let dir = std::env::temp_dir().join(format!("sc-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub/a.XML"), "<a/>").unwrap();
        std::fs::write(dir.join("b.txt"), "x").unwrap();
        let mut seen = vec![];
        for_each_text_file(&dir, &["xml"], |p, t| {
            seen.push((p.to_string(), t.to_string()))
        });
        assert_eq!(seen.len(), 1);
        assert!(seen[0].0.ends_with("a.XML"));
        let mut single = vec![];
        for_each_text_file(&dir.join("b.txt"), &["txt"], |p, _| {
            single.push(p.to_string())
        });
        assert_eq!(single, vec!["b.txt".to_string()]);
        std::fs::remove_dir_all(&dir).ok();
    }
}
