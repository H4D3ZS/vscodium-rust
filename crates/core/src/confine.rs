//! Workspace confinement: resolve a requested path the way the OS will and
//! refuse anything that ends up outside the root. Used by every place that
//! lets an agent or extension name a file (agent tools, ACP fs, Kortex VFS).

use std::path::{Component, Path, PathBuf};

/// Resolve `requested` (absolute, or relative to `root`) and return it only if
/// it stays inside `root`. The target need not exist (writes). Symlinks and
/// `..` are resolved on the existing part of the path, so neither a link that
/// points outside nor `link/..` can be used to leave the workspace.
pub fn resolve_within(root: &Path, requested: &Path) -> Result<PathBuf, String> {
    let root = root
        .canonicalize()
        .map_err(|e| format!("workspace root unavailable: {e}"))?;
    let full = if requested.is_absolute() {
        requested.to_path_buf()
    } else {
        root.join(requested)
    };
    let resolved = resolve(&full)?;
    if resolved.starts_with(&root) {
        Ok(resolved)
    } else {
        Err(format!("{} is outside the workspace", requested.display()))
    }
}

/// Canonicalize the longest existing prefix, then apply the rest lexically.
/// Any symlink met in that rest (a dangling one, or one reached after a `..`
/// over a missing directory) is refused: a write would follow it anywhere.
fn resolve(full: &Path) -> Result<PathBuf, String> {
    let comps: Vec<Component> = full.components().collect();
    for split in (1..=comps.len()).rev() {
        let prefix: PathBuf = comps[..split].iter().collect();
        let Ok(mut out) = prefix.canonicalize() else {
            continue;
        };
        for c in &comps[split..] {
            match c {
                Component::ParentDir => {
                    out.pop();
                }
                Component::CurDir => {}
                Component::Normal(name) => {
                    out.push(name);
                    if std::fs::symlink_metadata(&out).is_ok_and(|m| m.file_type().is_symlink()) {
                        return Err(format!("unresolvable symlink in path: {}", out.display()));
                    }
                }
                _ => return Err(format!("unsupported path: {}", full.display())),
            }
        }
        return Ok(out);
    }
    Err(format!("cannot resolve path: {}", full.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A canonical workspace `ws/` (with `src/main.rs`) and a sibling `outside/`.
    struct Fx {
        base: PathBuf,
    }
    impl Fx {
        fn new(tag: &str) -> Self {
            let base =
                std::env::temp_dir().join(format!("core-confine-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&base);
            std::fs::create_dir_all(base.join("ws/src")).unwrap();
            std::fs::create_dir_all(base.join("outside/a/b")).unwrap();
            std::fs::write(base.join("ws/src/main.rs"), "").unwrap();
            std::fs::write(base.join("outside/a/secret.txt"), "x").unwrap();
            Self {
                base: base.canonicalize().unwrap(),
            }
        }
        fn ws(&self) -> PathBuf {
            self.base.join("ws")
        }
        fn out(&self, rel: &str) -> PathBuf {
            self.base.join("outside").join(rel)
        }
        fn ok(&self, p: &str) -> bool {
            resolve_within(&self.ws(), Path::new(p)).is_ok()
        }
    }
    impl Drop for Fx {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.base);
        }
    }

    #[test]
    fn inside_paths_resolve_inside() {
        let fx = Fx::new("inside");
        assert_eq!(
            resolve_within(&fx.ws(), Path::new("src/main.rs")).unwrap(),
            fx.ws().join("src/main.rs")
        );
        for p in [
            ".",
            "src/new.rs",
            "new/dir/file.rs",
            "src/../src/main.rs",
            "new/../src/x.rs",
        ] {
            assert!(fx.ok(p), "{p}");
        }
        assert!(resolve_within(&fx.ws(), &fx.ws().join("src/main.rs")).is_ok());
    }

    #[test]
    fn parent_components_cannot_leave() {
        let fx = Fx::new("parent");
        for p in [
            "../outside/a/secret.txt",
            "../escape.txt",
            "src/../../escape.txt",
            "new/../../../x",
            "/etc/hosts",
        ] {
            assert!(!fx.ok(p), "{p}");
        }
        assert!(resolve_within(&fx.ws(), &fx.out("a/secret.txt")).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_cannot_leave() {
        let fx = Fx::new("links");
        std::os::unix::fs::symlink(fx.out("a/b"), fx.ws().join("link")).unwrap();
        std::os::unix::fs::symlink(fx.out("missing.txt"), fx.ws().join("dangling")).unwrap();
        for p in [
            "link/x.txt",
            "link/../secret.txt",
            "link/../new.txt",
            "dangling",
        ] {
            assert!(!fx.ok(p), "{p}");
        }
    }

    /// macOS `/var` -> `/private/var`: a root reached through a link still works.
    #[cfg(unix)]
    #[test]
    fn symlinked_root_accepts_its_own_files() {
        let fx = Fx::new("alias");
        let alias = fx.base.join("ws-alias");
        std::os::unix::fs::symlink(fx.ws(), &alias).unwrap();
        assert!(resolve_within(&alias, Path::new("src/new.rs")).is_ok());
        assert!(resolve_within(&alias, Path::new("../outside/new.txt")).is_err());
    }
}
