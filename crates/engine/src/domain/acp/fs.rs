//! Workspace-scoped file access for `fs/read_text_file` / `fs/write_text_file`.

use std::path::{Component, Path, PathBuf};

/// Resolves `requested` (absolute, or relative to `root`) and rejects anything
/// that lands outside `root`, including via `..` or symlinks. The target need
/// not exist (writes): the nearest existing ancestor is canonicalised instead.
pub fn resolve_in_root(root: &Path, requested: &Path) -> Result<PathBuf, String> {
    let root = root
        .canonicalize()
        .map_err(|e| format!("workspace root unavailable: {e}"))?;
    let joined = if requested.is_absolute() {
        requested.to_path_buf()
    } else {
        root.join(requested)
    };
    let normalized = normalize(&joined);
    let (existing, rest) = split_existing(&normalized);
    let base = existing
        .canonicalize()
        .map_err(|e| format!("cannot resolve {}: {e}", requested.display()))?;
    let resolved = if rest.as_os_str().is_empty() {
        base
    } else {
        base.join(rest)
    };
    if resolved.starts_with(&root) {
        Ok(resolved)
    } else {
        Err(format!("{} is outside the workspace", requested.display()))
    }
}

/// Directories whose contents can run code or widen an agent's reach.
const PROTECTED_DIRS: &[&str] = &[
    ".git",
    ".cursor",
    ".kiro",
    ".vscode",
    ".claude",
    ".agent",
    ".vscodium",
    "skills",
];

/// True when `resolved` (inside `root`) touches a path an agent must not write
/// without approval: git hooks/config, editor/agent config dirs, workspace extensions (`.vscodium`),
/// skills dirs, or any `mcp.json`.
pub fn is_protected(root: &Path, resolved: &Path) -> bool {
    let root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let rel = resolved.strip_prefix(&root).unwrap_or(resolved);
    rel.components().any(|c| {
        let n = c.as_os_str().to_string_lossy().to_lowercase();
        PROTECTED_DIRS.contains(&n.as_str()) || n == "mcp.json" || n == ".gitmodules"
    })
}

/// Lexically removes `.` and `..` components.
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Splits into (deepest existing ancestor, remaining non-existent suffix).
fn split_existing(path: &Path) -> (PathBuf, PathBuf) {
    let mut existing = path;
    let mut missing = Vec::new();
    while !existing.exists() {
        match (existing.file_name(), existing.parent()) {
            (Some(name), Some(parent)) => {
                missing.push(name);
                existing = parent;
            }
            _ => break,
        }
    }
    (existing.to_path_buf(), missing.into_iter().rev().collect())
}

/// Reads a UTF-8 file, optionally a 1-based `line` start and `limit` of lines.
pub fn read_text(
    root: &Path,
    path: &Path,
    line: Option<u32>,
    limit: Option<u32>,
) -> Result<String, String> {
    let full = resolve_in_root(root, path)?;
    let text = std::fs::read_to_string(&full).map_err(|e| format!("{}: {e}", path.display()))?;
    if line.is_none() && limit.is_none() {
        return Ok(text);
    }
    let skip = line.unwrap_or(1).saturating_sub(1) as usize;
    let take = limit.map_or(usize::MAX, |l| l as usize);
    Ok(text.split_inclusive('\n').skip(skip).take(take).collect())
}

/// Writes a file, creating parent directories inside the workspace.
pub fn write_text(root: &Path, path: &Path, content: &str) -> Result<(), String> {
    let full = resolve_in_root(root, path)?;
    if let Some(parent) = full.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    std::fs::write(&full, content).map_err(|e| format!("{}: {e}", path.display()))
}
