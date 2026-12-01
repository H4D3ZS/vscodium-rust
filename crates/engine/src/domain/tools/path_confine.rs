//! Workspace confinement for agent file tools: a path the model names must
//! resolve inside the workspace root and outside `.cursorignore`.

use anyhow::{anyhow, Result};
use std::path::{Path, PathBuf};

/// Resolve `path_str` (relative to `root`, or absolute) and refuse anything that
/// lands outside `root` ([`core_kit::resolve_within`]) or is ignored for AI access.
pub(crate) fn confine_to_root(root: &Path, path_str: &str) -> Result<PathBuf> {
    let resolved = core_kit::resolve_within(root, Path::new(path_str)).map_err(|e| anyhow!(e))?;
    ensure_not_ignored(root, &resolved)?;
    Ok(resolved)
}

fn ensure_not_ignored(root: &Path, path: &Path) -> Result<()> {
    let ignore = crate::cursor_compat::CursorIgnoreSet::load(
        root,
        crate::cursor_compat::IgnoreScope::AiAccess,
    );
    if ignore.is_ignored(path) {
        return Err(anyhow!("Path blocked by .cursorignore: {}", path.display()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A canonical workspace root plus a sibling directory outside it.
    fn fixture() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let base = std::fs::canonicalize(tmp.path()).unwrap();
        let (root, outside) = (base.join("ws"), base.join("outside"));
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(root.join("src/main.rs"), "fn main() {}").unwrap();
        std::fs::write(outside.join("secret.txt"), "x").unwrap();
        (tmp, root, outside)
    }

    fn escapes(root: &Path, p: &str) -> bool {
        confine_to_root(root, p).is_err()
    }

    #[test]
    fn paths_inside_the_workspace_resolve_inside_it() {
        let (_t, root, _) = fixture();
        assert_eq!(
            confine_to_root(&root, "src/main.rs").unwrap(),
            root.join("src/main.rs")
        );
        assert!(confine_to_root(&root, ".").unwrap().starts_with(&root));
        // New files (write targets) inside the workspace are allowed.
        assert!(confine_to_root(&root, "src/new.rs")
            .unwrap()
            .starts_with(&root));
        assert!(confine_to_root(&root, "new_dir/deeper/file.rs")
            .unwrap()
            .starts_with(&root));
        // `..` that stays inside is fine.
        assert!(confine_to_root(&root, "src/../src/main.rs")
            .unwrap()
            .starts_with(&root));
    }

    #[test]
    fn existing_files_outside_the_workspace_are_refused() {
        let (_t, root, outside) = fixture();
        assert!(escapes(&root, "../outside/secret.txt"));
        assert!(escapes(&root, outside.join("secret.txt").to_str().unwrap()));
        assert!(escapes(&root, "/etc/hosts"));
    }

    /// Write targets that do not exist yet must not escape through `..`.
    #[test]
    fn new_files_cannot_escape_through_parent_components() {
        let (_t, root, _) = fixture();
        assert!(escapes(&root, "../escape.txt"));
        assert!(escapes(&root, "../outside/new.txt"));
        assert!(escapes(&root, "src/../../escape.txt"));
        assert!(escapes(&root, "new_dir/../../../escape.txt"));
    }

    /// A symlinked directory inside the workspace pointing outside is not a way out.
    #[cfg(unix)]
    #[test]
    fn symlinked_directories_cannot_escape() {
        let (_t, root, outside) = fixture();
        std::os::unix::fs::symlink(&outside, root.join("link")).unwrap();
        assert!(escapes(&root, "link/secret.txt"));
        assert!(escapes(&root, "link/new.txt"));
    }

    /// A workspace reached through a symlinked root (macOS `/var` -> `/private/var`)
    /// still accepts its own new files.
    #[cfg(unix)]
    #[test]
    fn symlinked_root_accepts_new_files_inside() {
        let (_t, root, _) = fixture();
        let alias = root.parent().unwrap().join("ws-alias");
        std::os::unix::fs::symlink(&root, &alias).unwrap();
        assert!(confine_to_root(&alias, "src/new.rs").is_ok());
        assert!(escapes(&alias, "../outside/new.txt"));
    }

    /// A dangling link would send a write wherever it points.
    #[cfg(unix)]
    #[test]
    fn dangling_symlinks_are_refused() {
        let (_t, root, outside) = fixture();
        std::os::unix::fs::symlink(outside.join("not-yet.txt"), root.join("evil")).unwrap();
        assert!(escapes(&root, "evil"));
    }
}
