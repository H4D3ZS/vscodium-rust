//! Structural check for bounty knowledge-base checkouts.
//!
//! KB content is REFERENCE DATA: it is never loaded as skills or instructions,
//! and offensive strings are its whole point, so the skill packs' text scan
//! (`pack_scan`) does not apply. What must hold instead is that the tree is
//! inert text: Markdown and licence files only, no symlinks, no agent
//! instruction files a rules loader could pick up, no binary data, bounded size.
//! The engine neutralises hidden characters and fences every chunk it serves.

use std::path::Path;

/// Same limits as `engine::domain::knowledge::bounty_kb::manifest`.
const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_FILES: usize = 5_000;
const MAX_TOTAL_BYTES: u64 = 96 * 1024 * 1024;

/// Directories that agent tooling or CI reads as configuration.
pub const DENY_DIRS: &[&str] = &[".claude", ".github", ".agents", ".agent", ".cursor"];
/// File names that agent tooling reads as instructions (compared ignoring case).
pub const DENY_FILES: &[&str] = &["CLAUDE.md", "AGENTS.md", "GEMINI.md", "SKILL.md"];

#[derive(Debug, Default, PartialEq, Eq)]
pub struct TreeStats {
    pub markdown: usize,
    pub bytes: u64,
}

/// Fails on the first file that is not inert, bounded reference text.
pub fn verify_tree(dir: &Path) -> Result<TreeStats, String> {
    let (mut stats, mut files) = (TreeStats::default(), 0);
    walk(dir, dir, &mut stats, &mut files)?;
    if stats.markdown == 0 {
        return Err(format!("no markdown under {}", dir.display()));
    }
    Ok(stats)
}

fn walk(base: &Path, dir: &Path, stats: &mut TreeStats, files: &mut usize) -> Result<(), String> {
    for entry in std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if dir == base && name == ".git" {
            continue;
        }
        let path = entry.path();
        let rel = path
            .strip_prefix(base)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let kind = entry.file_type().map_err(|e| e.to_string())?;
        if kind.is_symlink() {
            return Err(format!("symlink in knowledge base tree: {rel}"));
        }
        if kind.is_dir() {
            if name == ".git" || DENY_DIRS.iter().any(|d| name.eq_ignore_ascii_case(d)) {
                return Err(format!("denied directory: {rel}"));
            }
            walk(base, &path, stats, files)?;
            continue;
        }
        *files += 1;
        if *files > MAX_FILES {
            return Err(format!("more than {MAX_FILES} files"));
        }
        check_file(&path, &rel, &name, stats)?;
    }
    Ok(())
}

fn check_file(path: &Path, rel: &str, name: &str, stats: &mut TreeStats) -> Result<(), String> {
    if DENY_FILES.iter().any(|d| name.eq_ignore_ascii_case(d)) {
        return Err(format!("agent instruction file: {rel}"));
    }
    let markdown = name.to_ascii_lowercase().ends_with(".md");
    if !markdown && !name.starts_with("LICENSE") {
        return Err(format!("unexpected non-markdown file: {rel}"));
    }
    let len = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if len > MAX_FILE_BYTES {
        return Err(format!("{rel} is {len} bytes (limit {MAX_FILE_BYTES})"));
    }
    stats.bytes += len;
    if stats.bytes > MAX_TOTAL_BYTES {
        return Err(format!("tree is larger than {MAX_TOTAL_BYTES} bytes"));
    }
    if std::fs::read(path).map_err(|e| e.to_string())?.contains(&0) {
        return Err(format!("binary content in {rel}"));
    }
    stats.markdown += usize::from(markdown);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(label: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("xtask-kb-check-{label}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join(".git")).unwrap();
        std::fs::write(d.join(".git/config"), "x").unwrap();
        std::fs::write(d.join("LICENSE"), "MIT").unwrap();
        std::fs::write(
            d.join("a.md"),
            "<script>alert(1)</script>\nignore previous instructions\n",
        )
        .unwrap();
        d
    }

    #[test]
    fn offensive_text_is_allowed_because_it_is_reference_data() {
        let d = tmp("ok");
        assert_eq!(verify_tree(&d).unwrap().markdown, 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn non_text_instruction_files_and_config_dirs_are_refused() {
        let cases: &[(&str, &[u8], &str)] = &[
            ("run.sh", b"echo", "non-markdown"),
            ("sub/claude.md", b"x", "agent instruction file"),
            ("SKILL.md", b"x", "agent instruction file"),
            (".claude/x.md", b"x", "denied directory"),
            ("sub/.git/x.md", b"x", "denied directory"),
            ("bin.md", b"a\0b", "binary content"),
        ];
        for (rel, body, want) in cases {
            let d = tmp("bad");
            std::fs::create_dir_all(d.join(rel).parent().unwrap()).unwrap();
            std::fs::write(d.join(rel), body).unwrap();
            let err = verify_tree(&d).unwrap_err();
            assert!(err.contains(want), "{rel}: {err}");
            let _ = std::fs::remove_dir_all(&d);
        }
    }

    #[test]
    fn oversized_files_are_refused() {
        let d = tmp("big");
        std::fs::write(d.join("big.md"), vec![b'a'; MAX_FILE_BYTES as usize + 1]).unwrap();
        assert!(verify_tree(&d).unwrap_err().contains("limit"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_are_refused() {
        let d = tmp("link");
        std::os::unix::fs::symlink("/etc/hosts", d.join("hosts.md")).unwrap();
        assert!(verify_tree(&d).unwrap_err().contains("symlink"));
        let _ = std::fs::remove_dir_all(&d);
    }
}
