//! The seam to craft-anything's website engine: photograph a page at some widths, and say how
//! alike two pictures are. The real implementation is `engine_probe` (feature `craft`); tests use
//! a fake, so nothing here ever needs a browser or the network.

use std::path::{Path, PathBuf};

/// What to photograph.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// A live page (the original).
    Url(String),
    /// A folder with an `index.html` (the build), served on loopback by the probe.
    Dir(PathBuf),
}

pub trait SiteProbe: Send + Sync {
    /// Writes `screenshot-<width>.png` per width (plus any notes it can) into `out`, which must
    /// not exist yet. Blocking: run it off the async runtime.
    fn capture(&self, source: &Source, out: &Path, widths: &[u32]) -> Result<(), String>;

    /// How alike two pictures are, 0..=100.
    fn similarity(&self, original: &Path, built: &Path) -> Result<f64, String>;
}

/// Used when the app is built without `--features craft`.
pub struct Unavailable;

const OFF: &str =
    "craft-anything is not compiled in; rebuild with `--features craft` (see docs/craft.md)";

impl SiteProbe for Unavailable {
    fn capture(&self, _: &Source, _: &Path, _: &[u32]) -> Result<(), String> {
        Err(OFF.into())
    }

    fn similarity(&self, _: &Path, _: &Path) -> Result<f64, String> {
        Err(OFF.into())
    }
}
