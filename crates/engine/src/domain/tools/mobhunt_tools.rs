//! In-process mobile app security analysis (`mobhunt_scan`), backed by the
//! `mobhunt` crate. Static only: every call is scope-authorized to an approved
//! local file (an APK/IPA inside the workspace) before any byte is read, and the
//! target is never executed.

use super::registry::AiTools;
use crate::domain::security::scope::file_target;
use anyhow::Result;
use serde_json::{json, Value};
use std::path::Path;

impl AiTools {
    /// Full static mobile security audit of an APK / IPA: SSL-pinning, WebView/JS
    /// bridges, deeplinks, crypto, hardcoded secrets, insecure storage, content
    /// providers, Flutter and SDK risk — findings carry CVSS and a 7-question
    /// submit gate. Authorized, in-workspace targets only; nothing is executed.
    pub(crate) async fn handle_mobhunt_scan(&self, args: Value) -> Result<Value> {
        let Some(raw) = args.get("path").and_then(Value::as_str) else {
            return Ok(json!({ "status": "error", "error": "missing 'path' (an .apk or .ipa file)" }));
        };
        let workspace = self.get_root_path();
        let guard: &crate::domain::security::scope::Guard = &self.mcp_registry.guard;
        let path = match file_target::authorize(guard, &workspace, "mobhunt_scan", raw) {
            Ok(p) => p,
            Err(message) => return Ok(json!({ "status": "denied", "message": message })),
        };
        let out = tokio::task::spawn_blocking(move || scan(&path)).await;
        Ok(match out {
            Ok(Ok(report)) => json!({ "status": "success", "report": report }),
            Ok(Err(e)) => json!({ "status": "error", "error": e.to_string() }),
            Err(e) => json!({ "status": "error", "error": format!("scan panicked: {e}") }),
        })
    }
}

/// Route an authorized target to the right MobHunt entry by extension.
fn scan(path: &Path) -> Result<mobhunt::models::ScanReport> {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "apk" => mobhunt::MobHuntEngine::scan_apk(path),
        "ipa" => mobhunt::MobHuntEngine::scan_ipa(path),
        other => Err(anyhow::anyhow!(
            "mobhunt_scan expects an .apk or .ipa file (got '.{other}')"
        )),
    }
}
