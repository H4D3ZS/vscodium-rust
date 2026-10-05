//! Tauri IPC for the cross-app vulnerability fingerprint network.
//!
//! A persistent (SQLite) database of component fingerprints and confirmed
//! vulnerability patterns, decoupled from the app they were first found in —
//! match a new target against it and a bug confirmed once elsewhere surfaces
//! as a scored hypothesis in minutes. Scope-gated: `fingerprint_match` refuses
//! anything the caller hasn't explicitly authorized (see `domain::fingerprint::Scope`).
//! Authorized testing / bug bounty use only.

use std::path::PathBuf;
use std::sync::OnceLock;

use crate::domain::fingerprint::{
    match_against, AppAnalysis, ComponentFingerprint, FingerprintMatch, FingerprintStore, Scope,
    VerificationStatus, VulnFingerprint,
};

fn store_path() -> Option<PathBuf> {
    std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .ok()
        .map(|h| PathBuf::from(h).join(".cyber-ifrit").join("fingerprint.sqlite3"))
}

fn store() -> Result<&'static FingerprintStore, String> {
    static STORE: OnceLock<Result<FingerprintStore, String>> = OnceLock::new();
    STORE
        .get_or_init(|| {
            let path = store_path().ok_or("no home directory — cannot locate fingerprint.sqlite3")?;
            FingerprintStore::open(&path).map_err(|e| e.to_string())
        })
        .as_ref()
        .map_err(|e| e.clone())
}

#[tauri::command]
pub fn fingerprint_list_components() -> Result<Vec<ComponentFingerprint>, String> {
    store()?.list_components().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn fingerprint_list_vulns() -> Result<Vec<VulnFingerprint>, String> {
    store()?.list_vulns().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn fingerprint_add_component(component: ComponentFingerprint) -> Result<(), String> {
    store()?.insert_component(&component).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn fingerprint_add_vuln(vuln: VulnFingerprint) -> Result<(), String> {
    store()?.insert_vuln(&vuln).map_err(|e| e.to_string())
}

/// Match a reduced target (`AppAnalysis`) against every known component and
/// vulnerability fingerprint, weighted by historical payout per class.
/// Refuses to return anything when `scope` is empty or doesn't cover the
/// target — this is the authorization gate, not just a filter.
#[tauri::command]
pub fn fingerprint_match(scope: Scope, analysis: AppAnalysis) -> Result<Vec<FingerprintMatch>, String> {
    let s = store()?;
    let components = s.list_components().map_err(|e| e.to_string())?;
    let vulns = s.list_vulns().map_err(|e| e.to_string())?;
    let weights = s.payout_weights().map_err(|e| e.to_string())?;
    Ok(match_against(&scope, &analysis, &components, &vulns, &weights))
}

/// Record that `analysis.app_id` matched `vuln_fingerprint_id`, so future
/// payout weighting and match history reflect it.
#[tauri::command]
pub fn fingerprint_record_match(app_id: String, vuln_fingerprint_id: String, score: f32) -> Result<(), String> {
    store()?
        .record_match(&app_id, &vuln_fingerprint_id, score, VerificationStatus::Pending)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn fingerprint_record_payout(vuln_fingerprint_id: String, program: String, amount: f64) -> Result<(), String> {
    store()?
        .record_payout(&vuln_fingerprint_id, &program, amount)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn fingerprint_payout_stats() -> Result<Vec<(String, usize, f64)>, String> {
    let stats = store()?.payout_stats().map_err(|e| e.to_string())?;
    Ok(stats
        .into_iter()
        .map(|(class, count, total)| (format!("{class:?}"), count, total))
        .collect())
}
