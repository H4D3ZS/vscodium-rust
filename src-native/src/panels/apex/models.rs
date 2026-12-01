

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApexSubTab {
    Overview,
    Scanner,
    Arsenal,
    Intercept,
    Repeater,
    Intruder,
    Oast,
    Sentinel,
    Jailbreak,
    Fingerprint,
    Correlation,
    BundleIntel,
    OpenCyber,
}

#[derive(Clone, Debug)]
pub struct SecretFinding {
    pub file: String,
    pub line: usize,
    pub rule: String,
    pub snippet: String,
    pub severity: &'static str,
}

#[derive(Clone, Debug)]
pub struct IntruderTabState {
    pub method: String,
    pub busy: bool,
    pub error: String,
    pub result: Option<::engine::intruder::IntruderResult>,
    pub only_anomalies: bool,
}

impl Default for IntruderTabState {
    fn default() -> Self {
        Self {
            method: "GET".to_string(),
            busy: false,
            error: String::new(),
            result: None,
            only_anomalies: false,
        }
    }
}

#[derive(Clone, Debug)]
#[derive(Default)]
pub struct OastTabState {
    pub payloads: Vec<::engine::oast::OastPayload>,
    pub expanded: Option<u64>,
    pub copied: String,
    pub error: String,
}


#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct IPhoneDeviceInfo {
    pub udid: String,
    pub name: String,
    pub model: String,
    pub ios_version: String,
    pub connection: String,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct IPhoneAppInfo {
    pub bundle_id: String,
    pub display_name: String,
    pub version: String,
    pub app_type: String,
    pub path: String,
    pub schemes: Vec<String>,
    pub allows_arbitrary_loads: bool,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct CairnFinding {
    pub id: String,
    pub description: String,
    pub kind: String, // "fact", "intent", "finding"
    pub created_at: Option<String>,
}



pub(super) const JB_CONSOLE_LINES: usize = 1000;
/// Console lines turned into elements per frame.
pub const JB_CONSOLE_VISIBLE: usize = 200;

pub struct ApexState {
    pub active_tab: ApexSubTab,
    pub findings: Vec<SecretFinding>,
    pub is_scanning: bool,
    pub files_scanned: usize,
    pub intruder: IntruderTabState,
    pub oast: OastTabState,
    pub jb_console: core_kit::CappedLines,
    // Live iOS hardware & bug bounty state
    pub connected_devices: Vec<IPhoneDeviceInfo>,
    pub selected_udid: Option<String>,
    pub device_apps: Vec<IPhoneAppInfo>,
    pub is_scanning_devices: bool,
    pub tunnel_active: bool,
    pub tunnel_port: u16,
    pub target_app: Option<String>,
    // Mirror & Real-time Interaction
    pub mirror_active: bool,
    pub mirror_stream_url: String,
    pub last_touch_coords: Option<(f64, f64)>,
    pub active_foreground_app: Option<String>,
    pub wda_forwarded: bool,
    #[allow(dead_code)]
    pub wda_session_id: Option<String>,
    pub wda_last_ui_dump: Option<String>,
    pub active_exploit_module: String,
    pub bounty_audit_running: bool,
    pub bounty_status_line: String,
    pub tunnel_port_reachable: bool,
    pub frida_available: bool,
    pub go_ios_available: bool,
    // Cairn AI Pentest Engine Integration
    pub cairn_server_running: bool,
    pub cairn_project_id: Option<String>,
    pub cairn_target_origin: String,
    pub cairn_target_goal: String,
    pub cairn_audit_running: bool,
    pub cairn_findings: Vec<CairnFinding>,
    // Real MobHunt SAST & Validation Engine State
    pub last_scan_report: Option<::engine::domain::mobhunt::models::ScanReport>,
    pub selected_mobhunt_finding: Option<usize>,
    pub active_generated_poc: Option<::engine::domain::mobhunt::validation::poc_generator::ExploitPoc>,
    pub active_h1_report: Option<String>,
    // Burp-style API interception proxy (Intercept tab)
    pub intercept_running: bool,
    pub intercept_port: u16,
    pub intercept_notice: String,
    // SecKnowledge 2.0 & Google PageBreak Verified Advisories
    pub secops_advisories: Vec<crate::engine::tartarus::SecOpsAdvisory>,
    pub selected_secops_advisory: Option<usize>,
    // Bundle Intel (JS/webpack/vite chunk secret scan)
    pub last_bundle_scan: Option<::engine::domain::security::chunk_secrets::ChunkScanSummary>,
    pub bundle_scan_running: bool,
}

impl Default for ApexState {
    fn default() -> Self {
        Self {
            active_tab: ApexSubTab::Overview,
            findings: vec![],
            is_scanning: false,
            files_scanned: 0,
            jb_console: core_kit::CappedLines::seeded(
                JB_CONSOLE_LINES,
                [
                    "[sentinel] Mobile Security Studio initialized.".to_string(),
                    "[sentinel] Connect an iOS device via USB or WiFi to begin device enumeration.".to_string(),
                ],
            ),
            connected_devices: vec![],
            selected_udid: None,
            device_apps: vec![],
            is_scanning_devices: false,
            tunnel_active: false,
            tunnel_port: 2222,
            target_app: None,
            mirror_active: false,
            mirror_stream_url: "http://127.0.0.1:3333".to_string(),
            last_touch_coords: None,
            active_foreground_app: None,
            wda_forwarded: false,
            wda_session_id: None,
            wda_last_ui_dump: None,
            intruder: IntruderTabState::default(),
            oast: OastTabState::default(),
            active_exploit_module: "SSL Pinning Bypass".to_string(),
            bounty_audit_running: false,
            bounty_status_line: "Idle — connect device to begin".to_string(),
            tunnel_port_reachable: false,
            frida_available: false,
            go_ios_available: false,
            // Cairn AI Pentest Engine Integration
            cairn_server_running: false,
            cairn_project_id: None,
            cairn_target_origin: "iOS Local Application Sandbox (Bundle)".to_string(),
            cairn_target_goal: "Discover hardcoded credentials, bypass auth boundaries, and dump secrets".to_string(),
            cairn_audit_running: false,
            cairn_findings: vec![],
            last_scan_report: None,
            selected_mobhunt_finding: None,
            active_generated_poc: None,
            active_h1_report: None,
            intercept_running: false,
            intercept_port: 0,
            intercept_notice: "Proxy stopped. Start it, then point the target app at it.".to_string(),
            secops_advisories: vec![
                crate::engine::tartarus::SecOpsAdvisory::new(
                    "Unsanitized Authorization Token Reflection in DOM Context",
                    crate::engine::tartarus::DeterministicProofArtifact::new_verified(
                        "auth::session_token_validate",
                        crate::engine::tartarus::PageBreakProofType::DeterministicWebInvariant {
                            canary_token: "canary_pb_7f9a2b".to_string(),
                            reflection_context: "Authorization: Bearer <untrusted_input>".to_string(),
                            dom_breach: true,
                        },
                        "[PageBreak Differential Execution Receipt]\n differential invariant:\n  Exec(Unpatched, PoC) => [DOM Reflection Breached, Canary Observed]\n  Exec(Patched, PoC)   => [Clean Validation, Canary Sanitized, Exit Code 0]",
                        crate::engine::tartarus::DifferentialStatus::ConfirmedVulnerability,
                        "cargo test --test differential_verification -- auth_canary_invariant",
                    ),
                    "--- a/src/auth.rs\n+++ b/src/auth.rs\n@@ -14,3 +14,3 @@\n-    render_html(format!(\"<span>{}</span>\", token));\n+    render_html(format!(\"<span>{}</span>\", html_escape(token)));",
                ).with_cvss(crate::engine::tartarus::CvssReassessment::new(
                    "CVE-2026-PB01",
                    "CVSS:3.1/AV:N/AC:L/PR:N/UI:R/S:C/C:H/I:H/A:N",
                    "CVSS:3.1/AV:N/AC:L/PR:N/UI:R/S:C/C:H/I:H/A:N",
                    8.8,
                )),
            ],
            selected_secops_advisory: Some(0),
            last_bundle_scan: None,
            bundle_scan_running: false,
        }
    }
}

// Thread-safe singleton for panel tab state
static APEX_STATE: std::sync::OnceLock<std::sync::Mutex<ApexState>> = std::sync::OnceLock::new();

pub(crate) fn get_apex_state() -> &'static std::sync::Mutex<ApexState> {
    APEX_STATE.get_or_init(|| std::sync::Mutex::new(ApexState::default()))
}

/// Runs `f` on the shared state unless the lock is poisoned.
pub(super) fn with_state(f: impl FnOnce(&mut ApexState)) {
    if let Ok(mut a) = get_apex_state().lock() {
        f(&mut a);
    }
}

/// Appends one line to the jailbreak/ops console.
pub(super) fn log(msg: impl Into<String>) {
    with_state(|a| a.jb_console.push(msg.into()));
}

pub fn clear_jb_console() {
    if let Ok(mut a) = get_apex_state().lock() {
        a.jb_console.clear();
    }
}

