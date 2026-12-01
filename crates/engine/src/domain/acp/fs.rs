//! Workspace-scoped file access for `fs/read_text_file` / `fs/write_text_file`.

use std::path::{Path, PathBuf};

/// Resolves `requested` (absolute, or relative to `root`) and rejects anything
/// that lands outside `root`, including via `..` or symlinks; see
/// [`core_kit::resolve_within`].
pub fn resolve_in_root(root: &Path, requested: &Path) -> Result<PathBuf, String> {
    core_kit::resolve_within(root, requested)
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
