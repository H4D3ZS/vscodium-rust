//! Tauri IPC for the live correlation engine — the piece that turns raw
//! "collection" (a hardcoded secret flagged by chunk-secrets, a request seen
//! in the Proxy, a write seen in Repeater/OAST) into scored, evidence-backed
//! "confirmation": the difference between flagging a secret and confirming it
//! was actually used in a live outbound request.
//!
//! One process-wide in-memory engine (not persisted — it's a session-scoped
//! triage aid, unlike the fingerprint network's durable SQLite store).
//! Authorized testing / bug bounty use only.

use std::sync::{Mutex, OnceLock};

use crate::domain::correlation::{CorrelationEngine, Finding, NetworkEvent, StaticFinding, StorageEvent};

fn engine() -> &'static Mutex<CorrelationEngine> {
    static E: OnceLock<Mutex<CorrelationEngine>> = OnceLock::new();
    E.get_or_init(|| Mutex::new(CorrelationEngine::new()))
}

#[tauri::command]
pub fn correlation_ingest_static(finding: StaticFinding) {
    engine().lock().unwrap().ingest_static(finding);
}

#[tauri::command]
pub fn correlation_ingest_network(event: NetworkEvent) {
    engine().lock().unwrap().ingest_network(event);
}

#[tauri::command]
pub fn correlation_ingest_storage(event: StorageEvent) {
    engine().lock().unwrap().ingest_storage(event);
}

#[tauri::command]
pub fn correlation_findings() -> Vec<Finding> {
    engine().lock().unwrap().findings()
}

#[tauri::command]
pub fn correlation_findings_since(since_ms: i64) -> Vec<Finding> {
    engine().lock().unwrap().findings_since(since_ms)
}

/// Mark "now" as the baseline — pair with `correlation_new_since_baseline` to
/// watch only what a specific action (e.g. one Repeater replay) produced.
#[tauri::command]
pub fn correlation_mark_baseline() {
    engine().lock().unwrap().mark_baseline();
}

#[tauri::command]
pub fn correlation_new_since_baseline() -> Vec<Finding> {
    engine().lock().unwrap().new_since_baseline()
}
