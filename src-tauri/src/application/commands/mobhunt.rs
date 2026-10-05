//! Tauri IPC for MobHunt — the mobile (iOS/Android) static security-audit
//! engine. The engine itself (`domain::mobhunt`) is a complete, rayon-
//! parallelized scanner for IPA/APK bundles (secrets, endpoints, CVSS-scored
//! findings, HackerOne-style report + PoC generation); this file is the wire.
//!
//! Scans run on `spawn_blocking` — unzipping and walking a real app bundle
//! can take real time, and the engine is CPU-bound sync code, not async.

use std::path::PathBuf;

use crate::domain::mobhunt::models::{AppMetadata, Finding, ScanReport};
use crate::domain::mobhunt::validation::poc_generator::ExploitPoc;
use crate::domain::mobhunt::MobHuntEngine;

async fn run_blocking<F, T>(f: F) -> Result<T, String>
where
    F: FnOnce() -> anyhow::Result<T> + Send + 'static,
    T: Send + 'static,
{
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| format!("scan task panicked: {e}"))?
        .map_err(|e| e.to_string())
}

/// Scan an iOS `.ipa` for hardcoded secrets, endpoints, and CVSS-scored
/// findings (ATS, keychain, entitlements, custom URL schemes, etc).
#[tauri::command]
pub async fn mobhunt_scan_ipa(path: String) -> Result<ScanReport, String> {
    run_blocking(move || MobHuntEngine::scan_ipa(&PathBuf::from(path))).await
}

/// Scan an Android `.apk` for hardcoded secrets, endpoints, and CVSS-scored
/// findings (manifest permissions, network security config, exported
/// components, etc).
#[tauri::command]
pub async fn mobhunt_scan_apk(path: String) -> Result<ScanReport, String> {
    run_blocking(move || MobHuntEngine::scan_apk(&PathBuf::from(path))).await
}

/// Scan an already-extracted app bundle directory (either platform —
/// auto-detected from `Info.plist` / `AndroidManifest.xml`). Useful when the
/// bundle was pulled from a connected device rather than built locally.
#[tauri::command]
pub async fn mobhunt_scan_bundle_dir(path: String) -> Result<ScanReport, String> {
    run_blocking(move || MobHuntEngine::scan_bundle_dir(&PathBuf::from(path))).await
}

/// Render a single finding as a HackerOne-style Markdown report.
#[tauri::command]
pub fn mobhunt_generate_h1_report(finding: Finding, app: Option<AppMetadata>) -> String {
    MobHuntEngine::generate_h1_report(&finding, app.as_ref())
}

/// Generate a proof-of-concept for a finding, when the rule supports it
/// (`None` if the finding's class has no automatic PoC).
#[tauri::command]
pub fn mobhunt_generate_poc(finding: Finding, package_or_bundle_id: Option<String>) -> Option<ExploitPoc> {
    MobHuntEngine::generate_poc(&finding, package_or_bundle_id.as_deref())
}
