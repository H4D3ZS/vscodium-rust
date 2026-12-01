//! The `Analyzer` trait, target detection and a small report cache.

use crate::model::{caps, Report, TargetKind};
use crate::util::sha256_hex;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// One target family. `detect` is a cheap magic/structure check on the bytes;
/// `analyze` parses them. Neither may execute the target.
pub trait Analyzer: Sync {
    fn name(&self) -> &'static str;
    fn kind(&self) -> TargetKind;
    fn detect(&self, data: &[u8]) -> bool;
    fn analyze(&self, path: &str, data: &[u8]) -> Result<Report, String>;
}

/// Most specific first: managed PE before plain PE, APK/asar before the
/// firmware signature scan, which accepts anything.
fn analyzers() -> [&'static dyn Analyzer; 5] {
    [
        &crate::dotnet::DotNet,
        &crate::native::Native,
        &crate::apk::Apk,
        &crate::electron::Electron,
        &crate::firmware::Firmware,
    ]
}

pub fn detect(data: &[u8]) -> Option<&'static dyn Analyzer> {
    analyzers().into_iter().find(|a| a.detect(data))
}

/// Analyze one regular file (read capped at `MAX_FILE_BYTES`).
pub fn analyze_file(path: &Path) -> Result<Report, String> {
    let meta =
        std::fs::metadata(path).map_err(|e| format!("cannot stat {}: {e}", path.display()))?;
    if !meta.is_file() {
        return Err(format!("{} is not a regular file", path.display()));
    }
    let data =
        core_kit::read_bytes_capped(path, caps::MAX_FILE_BYTES).map_err(|e| e.to_string())?;
    let shown = path.to_string_lossy().into_owned();
    let analyzer = detect(&data).ok_or("no analyzer recognised this file")?;
    let mut report = analyzer.analyze(&shown, &data)?;
    report.size = meta.len();
    report.sha256 = sha256_hex(&data);
    if meta.len() > caps::MAX_FILE_BYTES {
        report.truncated = true;
        report.limitations.push(format!(
            "only the first {} MiB were read",
            caps::MAX_FILE_BYTES >> 20
        ));
    }
    report
        .limitations
        .push("static analysis only: the target was never executed".into());
    Ok(report)
}

type Key = (PathBuf, u64, u64);
static CACHE: Mutex<Vec<(Key, Arc<Report>)>> = Mutex::new(Vec::new());
const CACHE_SLOTS: usize = 4;

fn key_of(path: &Path) -> Option<Key> {
    let canon = std::fs::canonicalize(path).ok()?;
    let meta = std::fs::metadata(&canon).ok()?;
    let mtime = meta
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_nanos() as u64;
    Some((canon, meta.len(), mtime))
}

/// Like `analyze_file`, memoised on (path, size, mtime) so several tool calls
/// on the same target parse it once.
pub fn analyze_cached(path: &Path) -> Result<Arc<Report>, String> {
    let key = key_of(path);
    if let Some(k) = &key {
        let cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, r)) = cache.iter().find(|(ck, _)| ck == k) {
            return Ok(r.clone());
        }
    }
    let report = Arc::new(analyze_file(path)?);
    if let Some(k) = key {
        let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if cache.len() >= CACHE_SLOTS {
            cache.remove(0);
        }
        cache.push((k, report.clone()));
    }
    Ok(report)
}
