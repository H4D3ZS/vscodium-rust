//! Builds an approved `.rs-vsix` source tree with the user's `cargo`.
//!
//! Build time is untrusted too (`build.rs`, proc-macros): the caller must have
//! shown the user the declared capabilities and source path and recorded
//! approval first. The build runs on a verified copy, in a dedicated per-hash
//! directory, with a scrubbed environment and a time limit.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use extension_protocol::package::{copy_tree, verify, Manifest};

pub struct Builder {
    pub cache_dir: PathBuf,
    /// Directory containing the IDE's bundled `extension-sdk` crate; the
    /// extension's `extension-sdk = "0.1"` dependency is patched to it.
    pub sdk_dir: PathBuf,
    pub offline: bool,
    pub timeout: Duration,
}

impl Builder {
    pub fn new(cache_dir: PathBuf, sdk_dir: PathBuf) -> Self {
        Self { cache_dir, sdk_dir, offline: false, timeout: Duration::from_secs(600) }
    }

    fn work_dir(&self, m: &Manifest) -> PathBuf {
        self.cache_dir.join(&m.id).join(&m.sha256[..16])
    }

    /// Path of the built binary if it is already in the cache.
    pub fn cached(&self, m: &Manifest) -> Option<PathBuf> {
        let w = self.work_dir(m);
        [w.join("target/release").join(&m.bin), w.join("src/target/release").join(&m.bin)].into_iter().find(|p| p.is_file())
    }

    pub fn build(&self, src: &Path, m: &Manifest) -> Result<PathBuf, String> {
        if let Some(bin) = self.cached(m) {
            return Ok(bin);
        }
        let work = self.work_dir(m);
        let _ = std::fs::remove_dir_all(&work);
        let copy = work.join("src");
        copy_tree(src, &copy)?;
        // Verify what will actually be compiled, not what was on disk earlier.
        let checked = verify(&copy)?;
        if checked.sha256 != m.sha256 {
            return Err("source changed between approval and build".into());
        }
        let log = work.join("build.log");
        let log_file = std::fs::File::create(&log).map_err(|e| e.to_string())?;
        let mut cmd = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
        cmd.args(["build", "--release", "--manifest-path"]).arg(copy.join("Cargo.toml"));
        let sdk = self.sdk_dir.join("extension-sdk");
        cmd.arg("--config").arg(format!("patch.crates-io.extension-sdk.path={:?}", sdk.to_string_lossy()));
        if self.offline {
            cmd.arg("--offline");
        }
        cmd.env_clear().current_dir(&copy).env("CARGO_TARGET_DIR", work.join("target"));
        for key in ["PATH", "HOME", "CARGO_HOME", "RUSTUP_HOME", "RUSTUP_TOOLCHAIN", "TMPDIR", "USERPROFILE", "SystemRoot"] {
            if let Some(v) = std::env::var_os(key) {
                cmd.env(key, v);
            }
        }
        cmd.stdin(Stdio::null()).stdout(log_file.try_clone().map_err(|e| e.to_string())?).stderr(log_file);
        let mut child = cmd.spawn().map_err(|e| format!("cannot run cargo: {e}"))?;
        let start = Instant::now();
        let status = loop {
            if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
                break s;
            }
            if start.elapsed() > self.timeout {
                let _ = child.kill();
                let _ = child.wait();
                return Err("build timed out".into());
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        if !status.success() {
            let text = std::fs::read_to_string(&log).unwrap_or_default();
            let tail: String = text.lines().rev().take(15).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n");
            return Err(format!("build failed:\n{tail}"));
        }
        self.cached(m).ok_or_else(|| format!("build produced no binary named `{}`", m.bin))
    }
}
