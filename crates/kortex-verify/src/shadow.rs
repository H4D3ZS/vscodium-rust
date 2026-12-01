//! Shadow copy of a workspace plus the `cargo check` run against it.

use anyhow::Result;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::TempDir;

use crate::Diagnostic;

pub struct ShadowVFS {
    _temp_dir: TempDir,
    pub mount_path: PathBuf,
}

impl ShadowVFS {
    pub fn new(root: &Path) -> Result<Self> {
        let temp = tempfile::tempdir()?;
        let mount_path = temp.path().to_path_buf();
        
        // Mirror basic structure
        self::mirror_recursive(root, &mount_path, 0)?;
        
        Ok(Self {
            _temp_dir: temp,
            mount_path,
        })
    }

    pub fn apply_patch(&self, relative_path: &Path, content: &str) -> Result<()> {
        let full_path = self.mount_path.join(relative_path);
        if let Some(parent) = full_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&full_path, content)?;
        Ok(())
    }
}

fn mirror_recursive(source: &Path, target: &Path, depth: usize) -> Result<()> {
    if depth > 5 { return Ok(()); } // Safety limit
    
    if !target.exists() {
        fs::create_dir_all(target)?;
    }
    
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        
        // Skip noise
        if name == "target" || name == ".git" || name == ".hades_cache" || name == ".aim" {
            continue;
        }
        
        let target_path = target.join(name);
        if path.is_dir() {
            // Only mirror src and top-level files for speed, unless deep mirror is needed
            if name == "src" || depth == 0 {
                mirror_recursive(&path, &target_path, depth + 1)?;
            }
        } else {
            fs::copy(&path, &target_path)?;
        }
    }
    Ok(())
}

pub struct SymbolicVerifier;

impl SymbolicVerifier {
    pub fn verify_cargo(path: &Path, original_root: &Path) -> Result<Vec<Diagnostic>> {
        let target_dir = original_root.join("target");
        
        let output = Command::new("cargo")
            .arg("check")
            .arg("--message-format=json")
            .env("CARGO_TARGET_DIR", target_dir) // Share target dir for speed
            .current_dir(path)
            .output()?;
            
        let stdout = String::from_utf8_lossy(&output.stdout);
        let mut diagnostics = Vec::new();
        
        for line in stdout.lines() {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(line) {
                if val["reason"] == "compiler-message" {
                    if let Some(diag) = Diagnostic::from_cargo(&val["message"]) {
                        diagnostics.push(diag);
                    }
                }
            }
        }
        
        Ok(diagnostics)
    }
}

pub struct ReasoningLoop {
    original_root: PathBuf,
}

impl ReasoningLoop {
    pub fn new(root: &Path) -> Self {
        Self {
            original_root: root.to_path_buf(),
        }
    }

    /// Verifies a code change in a temporary shadow VFS.
    /// Returns the diagnostics if there are errors.
    pub fn verify_candidate(&self, relative_path: &Path, content: &str) -> Result<Vec<Diagnostic>> {
        let shadow = ShadowVFS::new(&self.original_root)?;
        shadow.apply_patch(relative_path, content)?;
        
        SymbolicVerifier::verify_cargo(&shadow.mount_path, &self.original_root)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shadow_copy_skips_target_and_git_and_accepts_patches() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir_all(root.path().join("src")).unwrap();
        fs::create_dir_all(root.path().join("target")).unwrap();
        fs::write(root.path().join("Cargo.toml"), "x").unwrap();
        fs::write(root.path().join("src/lib.rs"), "old").unwrap();
        fs::write(root.path().join("target/junk"), "x").unwrap();

        let shadow = ShadowVFS::new(root.path()).unwrap();
        assert!(shadow.mount_path.join("Cargo.toml").is_file());
        assert!(shadow.mount_path.join("src/lib.rs").is_file());
        assert!(!shadow.mount_path.join("target").exists());

        shadow.apply_patch(Path::new("src/new/mod.rs"), "new").unwrap();
        assert_eq!(fs::read_to_string(shadow.mount_path.join("src/new/mod.rs")).unwrap(), "new");
        assert_eq!(fs::read_to_string(root.path().join("src/lib.rs")).unwrap(), "old");
    }
}
