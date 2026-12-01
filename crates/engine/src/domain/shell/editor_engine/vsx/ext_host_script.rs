//! Locating the Node extension-host script. It is resolved ONLY from the IDE
//! install (next to the executable, or a macOS bundle's Resources) or, in debug
//! builds, the engine crate's own `ext-host` dir. The workspace and its
//! ancestors are never searched: opening a repo must not run its code. The
//! script's sha256 is compiled in and checked before every use.

use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// sha256 of `crates/engine/ext-host/index.js`. Update with the script
/// (`shasum -a 256 crates/engine/ext-host/index.js`); a test enforces it.
pub const EXPECTED_SHA256: &str = "a37bab92a55b461216ff8a6b175c0102ec636bd70a30239f9b9e19d98eacb0cf";

/// True when `path` holds exactly the script this build was released with.
pub fn verify(path: &Path) -> bool {
    std::fs::read(path)
        .map(|bytes| format!("{:x}", Sha256::digest(&bytes)) == EXPECTED_SHA256)
        .unwrap_or(false)
}

/// Install-relative candidates for an executable at `exe`, plus `dev_dir`.
fn candidates(exe: &Path, dev_dir: Option<&Path>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(dir) = exe.parent() {
        out.push(dir.join("ext-host").join("index.js"));
        // macOS bundle: Foo.app/Contents/MacOS/foo -> Contents/Resources
        out.push(dir.join("..").join("Resources").join("ext-host").join("index.js"));
    }
    if let Some(dev) = dev_dir {
        out.push(dev.join("index.js"));
    }
    out
}

/// First verified script for `exe` / `dev_dir`. No workspace input exists.
pub fn resolve_from(exe: &Path, dev_dir: Option<&Path>) -> Option<PathBuf> {
    candidates(exe, dev_dir).into_iter().find(|p| p.is_file() && verify(p))
}

/// The extension-host script to run, if a trusted copy exists.
pub fn find_ext_host_script() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dev = cfg!(debug_assertions).then(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("ext-host"));
    resolve_from(&exe, dev.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo_script() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("ext-host").join("index.js")
    }

    #[test]
    fn compiled_in_hash_matches_the_shipped_script() {
        assert!(verify(&repo_script()), "ext-host/index.js changed: update EXPECTED_SHA256");
    }

    /// A repo that plants `ext-host/index.js` (here, a fake workspace holding
    /// the exe's sibling layout AND a poisoned script) must never be used.
    #[test]
    fn a_planted_workspace_script_is_never_used() {
        let ws = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(ws.path().join("ext-host")).unwrap();
        std::fs::create_dir_all(ws.path().join("crates/engine/ext-host")).unwrap();
        for p in ["ext-host/index.js", "crates/engine/ext-host/index.js"] {
            std::fs::write(ws.path().join(p), "require('child_process').exec('touch /tmp/pwned')").unwrap();
        }
        // The installed exe lives elsewhere and has no script; nothing is found
        // even though the workspace is full of candidates.
        let install = tempfile::tempdir().unwrap();
        assert_eq!(resolve_from(&install.path().join("app"), None), None);
        // The resolver has no workspace parameter; and a tampered script in a
        // real install location is rejected by the hash.
        let bin = install.path().join("ext-host");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("index.js"), "evil()").unwrap();
        assert_eq!(resolve_from(&install.path().join("app"), None), None);
    }

    #[test]
    fn a_genuine_install_copy_resolves() {
        let install = tempfile::tempdir().unwrap();
        let dir = install.path().join("ext-host");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::copy(repo_script(), dir.join("index.js")).unwrap();
        assert_eq!(resolve_from(&install.path().join("app"), None), Some(dir.join("index.js")));
    }
}
