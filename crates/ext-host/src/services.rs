//! What the embedding app supplies to extensions, and the workspace path sandbox.

use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

/// HTTP GET provided by the app. The app implements it over
/// `engine::domain::exfil::safe_fetch` (SSRF guard, host approval).
pub trait HttpFetcher: Send + Sync {
    fn get(&self, url: &str, max_bytes: usize) -> Result<Vec<u8>, String>;
}

pub trait SettingsSource: Send + Sync {
    fn get(&self, key: &str) -> Option<String>;
}

#[derive(Clone, Default)]
pub struct Services {
    pub workspace_root: Option<PathBuf>,
    pub settings: Option<Arc<dyn SettingsSource>>,
    /// `None` means no network at all, even for extensions holding `http`.
    pub http: Option<Arc<dyn HttpFetcher>>,
}

/// Directories extensions may never write: they can run code on next open.
const PROTECTED: &[&str] = &[".git", ".vscodium", ".vscode", ".cursor", ".kiro", ".claude", ".agent"];

/// Resolves `rel` inside `root`. Rejects absolute paths, `..`, and symlink escapes.
/// With `for_write`, also rejects protected directories.
pub fn sandbox_path(root: &Path, rel: &str, for_write: bool) -> Result<PathBuf, String> {
    let rel_path = Path::new(rel);
    if rel.is_empty() || rel_path.is_absolute() {
        return Err("path must be relative to the workspace".into());
    }
    let mut parts = Vec::new();
    for c in rel_path.components() {
        match c {
            Component::Normal(p) => parts.push(p.to_string_lossy().into_owned()),
            Component::CurDir => {}
            _ => return Err("path may not leave the workspace".into()),
        }
    }
    if parts.is_empty() {
        return Err("empty path".into());
    }
    if for_write && PROTECTED.iter().any(|p| parts[0].eq_ignore_ascii_case(p)) {
        return Err(format!("writes to `{}` are not allowed", parts[0]));
    }
    let canon_root = root.canonicalize().map_err(|e| format!("workspace: {e}"))?;
    let full = canon_root.join(parts.iter().collect::<PathBuf>());
    // Canonicalize the deepest existing ancestor so a symlink cannot lead out.
    let mut probe = full.as_path();
    while !probe.exists() {
        probe = probe.parent().ok_or("invalid path")?;
    }
    let canon = probe.canonicalize().map_err(|e| e.to_string())?;
    if !canon.starts_with(&canon_root) {
        return Err("path resolves outside the workspace".into());
    }
    Ok(full)
}

#[cfg(test)]
mod tests {
    use super::sandbox_path;

    #[test]
    fn writes_cannot_escape_or_touch_protected_dirs() {
        let ws = std::env::temp_dir();
        assert!(sandbox_path(&ws, "../x", true).is_err());
        assert!(sandbox_path(&ws, "/etc/passwd", false).is_err());
        assert!(sandbox_path(&ws, ".git/hooks/pre-commit", true).is_err());
        assert!(sandbox_path(&ws, ".vscodium/extensions/e/extension.toml", true).is_err());
        assert!(sandbox_path(&ws, "src/a.rs", true).is_ok());
    }
}
