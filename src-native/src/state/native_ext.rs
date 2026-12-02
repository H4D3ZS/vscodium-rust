//! Glue between the app and `ext-host` (`.rs-vsix` native extensions): builds the extension manager,
//! routes extension HTTP through the engine's SSRF-guarded `safe_fetch`, and
//! exposes extension language features to the editor.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ::engine::domain::exfil::safe_fetch::{fetch, FetchPolicy, SystemResolver};
use ::engine::domain::shell::editor_engine::completion::{CompletionItem, CompletionKind};
use ::engine::domain::shell::editor_engine::decorations::{DiagnosticMarker, DiagnosticSeverity};
use ::engine::domain::shell::editor_engine::vsx::{ExtLanguageHost, HoverInfo};
use ext_host::{
    Approvals, Builder, ExtensionManager, HostConfig, HttpFetcher, ProcConfig, Services, Severity,
};

/// `<config dir>/vscodium-rust/extensions`: installed `.rs-vsix` sources.
pub fn user_dir() -> PathBuf {
    config_root().join("extensions")
}

fn config_root() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("vscodium-rust")
}

/// Directory holding the bundled `extension-sdk` crate that extension builds use.
fn sdk_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("VSCODIUM_SDK_DIR") {
        return PathBuf::from(p);
    }
    let beside = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| d.join("sdk")));
    match beside {
        Some(p) if p.is_dir() => p,
        _ => PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../crates"),
    }
}

/// GET through `safe_fetch`: TLS verified, private addresses blocked, hosts
/// outside the allowlist need the user's approval.
struct SafeFetch;

impl HttpFetcher for SafeFetch {
    fn get(&self, url: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
        let url = url.to_string();
        // Own thread + runtime: never nest inside the caller's tokio context.
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| e.to_string())?;
            let policy = FetchPolicy {
                max_bytes,
                ..FetchPolicy::default()
            };
            let got = rt
                .block_on(fetch(&url, &policy, &SystemResolver, None))
                .map_err(|e| e.to_string())?;
            if !(200..300).contains(&got.status) {
                return Err(format!("HTTP {}", got.status));
            }
            Ok(got.body.into_bytes())
        })
        .join()
        .unwrap_or_else(|_| Err("fetch thread panicked".into()))
    }
}

/// Builds the manager for `workspace` and loads extensions on a worker thread
/// (activation runs wasm, so it must not block the UI).
pub fn new_manager(workspace: &Path) -> Arc<ExtensionManager> {
    let dir = user_dir();
    let workspace = workspace.is_dir().then(|| workspace.to_path_buf());
    let services = Services {
        workspace_root: workspace.clone(),
        settings: None,
        http: Some(Arc::new(SafeFetch)),
    };
    let cfg = HostConfig {
        services,
        approvals: Approvals::new(config_root().join("extension-approvals.json")),
        builder: Builder::new(config_root().join("extension-cache"), sdk_dir()),
        proc: ProcConfig::default(),
    };
    let mgr = Arc::new(ExtensionManager::new(cfg, dir, workspace));
    let bg = mgr.clone();
    std::thread::spawn(move || bg.reload());
    mgr
}

/// Adapter handed to `LanguageServiceRegistry::active_ext_host`.
pub struct NativeLang(pub Arc<ExtensionManager>);

impl std::fmt::Debug for NativeLang {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("NativeLang")
    }
}

fn marker(d: &ext_host::Diagnostic) -> DiagnosticMarker {
    let end = if d.end_line == d.line {
        d.end_column.max(d.column + 1)
    } else {
        d.column + 1
    };
    DiagnosticMarker {
        row: d.line as usize,
        start_col: d.column as usize,
        end_col: end as usize,
        severity: match d.severity {
            Severity::Error => DiagnosticSeverity::Error,
            Severity::Warning => DiagnosticSeverity::Warning,
            Severity::Information => DiagnosticSeverity::Information,
            Severity::Hint => DiagnosticSeverity::Hint,
        },
        message: d.message.clone(),
        source: "extension".into(),
    }
}

impl ExtLanguageHost for NativeLang {
    fn completions(
        &self,
        path: &Path,
        _language: &str,
        row: usize,
        col: usize,
    ) -> Vec<CompletionItem> {
        let items = self
            .0
            .complete(&path.to_string_lossy(), row as u32, col as u32);
        items
            .into_iter()
            .map(|i| CompletionItem {
                insert_text: i.insert_text.unwrap_or_else(|| i.label.clone()),
                label: i.label,
                kind: CompletionKind::Function,
                detail: i.detail.unwrap_or_default(),
                replace_start: None,
                docs: String::new(),
                source: "Extensions".into(),
            })
            .collect()
    }

    fn hover(
        &self,
        path: &Path,
        _language: &str,
        _text: &str,
        row: usize,
        col: usize,
    ) -> Option<HoverInfo> {
        let docs = self
            .0
            .hover(&path.to_string_lossy(), row as u32, col as u32)?;
        Some(HoverInfo {
            title: "Extension".into(),
            signature: String::new(),
            docs,
            start_col: col,
            end_col: col,
        })
    }

    fn diagnostics(&self, path: &Path) -> Vec<DiagnosticMarker> {
        let want = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        self.0
            .diagnostics()
            .get(&want)
            .map(|v| v.iter().map(marker).collect())
            .unwrap_or_default()
    }

    fn all_diagnostics(&self) -> HashMap<PathBuf, Vec<DiagnosticMarker>> {
        self.0
            .diagnostics()
            .into_iter()
            .map(|(p, v)| (p, v.iter().map(marker).collect()))
            .collect()
    }
}

pub fn language_host(mgr: &Arc<ExtensionManager>) -> Arc<dyn ExtLanguageHost> {
    Arc::new(NativeLang(mgr.clone()))
}
