use super::*;
use ::engine::domain::mobhunt::models as mh;
use ::engine::domain::sentinel::jbops;
use serde_json::Value;

/// Static audit of one app: live go-ios metadata (or the cached app list), run through
/// `jbops::audit_app_security` and MobHunt's 7-question gate.
pub fn audit_target_app_background(bundle_id: String) {
    std::thread::spawn(move || run_audit(&bundle_id));
}

fn run_audit(bid: &str) {
    with_state(|a| {
        a.bounty_audit_running = true;
        a.target_app = Some(bid.to_string());
        a.bounty_status_line =
            "[Phase 1/3] Querying go-ios for live app metadata on device...".to_string();
        a.jb_console
            .push(format!("[audit] ▶ Starting real security audit on '{bid}'"));
    });
    let meta = live_app_meta(bid).or_else(|| cached_app_json(bid));
    with_state(|a| {
        a.bounty_status_line =
            "[Phase 2/3] Running jbops::audit_app_security analysis...".to_string()
    });
    let Some(app) = meta else {
        with_state(|a| {
            a.jb_console.push(format!(
                "[audit] ⚠ No metadata found for '{bid}' — device disconnected and no cached data"
            ));
            a.jb_console.push(
                "[audit] → Connect iPhone via USB, tap Trust, run 'Scan Devices' first".to_string(),
            );
            a.bounty_audit_running = false;
            a.bounty_status_line =
                "Audit failed — device not connected. Reconnect and retry.".to_string();
        });
        return;
    };
    let new_findings = gated_findings(bid, &app);
    let static_count = analyze_app_in_apex(bid);
    commit_findings(bid, new_findings, static_count);
}

/// The app's entry in the live go-ios app list, if the device answers.
fn live_app_meta(bid: &str) -> Option<Value> {
    let Ok(rt) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        log("[audit] ⚠ Failed to create tokio runtime for live scan");
        return None;
    };
    if jbops::go_ios_path().is_none() {
        log("[audit] ⚠ go-ios not found — set GO_IOS_PATH or place ios.exe in repo root");
        log("[audit] Falling back to static bundle analysis from known device_apps cache");
        return None;
    }
    match rt.block_on(jbops::list_apps(None)) {
        Ok(apps) => {
            log(format!(
                "[audit] ✓ go-ios returned {} apps from device",
                apps.len()
            ));
            apps.into_iter()
                .find(|app| app.get("bundle").and_then(Value::as_str) == Some(bid))
        }
        Err(e) => {
            log(format!("[audit] ⚠ go-ios list_apps failed: {e}"));
            log("[audit] → Plug in phone, tap Trust, check USB cable, then retry");
            log("[audit] Continuing with cached device_apps metadata if available");
            None
        }
    }
}

fn cached_app_json(bid: &str) -> Option<Value> {
    let a = get_apex_state().lock().ok()?;
    let app = a.device_apps.iter().find(|app| app.bundle_id == bid)?;
    Some(serde_json::json!({
        "bundle": app.bundle_id,
        "name": app.display_name,
        "version": app.version,
        "type": app.app_type,
        "path": app.path,
        "schemes": app.schemes,
        "allows_arbitrary_loads": app.allows_arbitrary_loads,
        "entitlements": {},
    }))
}

fn json_str(v: &Value, key: &str, default: &str) -> String {
    v.get(key)
        .and_then(Value::as_str)
        .unwrap_or(default)
        .to_string()
}

/// Wraps one raw jbops finding as a MobHunt finding so the gate can judge it.
fn mob_finding(f: &Value, bid: &str, seq: usize) -> mh::Finding {
    let rule = json_str(f, "rule", "Unknown Rule");
    let line = f.get("line").and_then(Value::as_u64).unwrap_or(1) as usize;
    let impact = json_str(f, "impact", "");
    mh::Finding {
        id: format!("MOB-{line}-{seq}"),
        rule_id: rule.clone(),
        title: rule.clone(),
        vuln_class: rule.to_ascii_lowercase().replace(' ', "_"),
        severity: mh::Severity::from_str(&json_str(f, "severity", "Low")),
        platform: mh::Platform::Ios,
        file_path: json_str(f, "file", bid),
        line,
        snippet: json_str(f, "snippet", ""),
        description: impact.clone(),
        impact,
        // jbops emits rule/severity/file/line/snippet/impact. It does NOT emit
        // remediation, CVSS or reproduction steps, so those stay empty rather than
        // being padded with generic filler.
        remediation: json_str(f, "remediation", ""),
        cvss: mh::CvssData::default(),
        gate: mh::GateResult {
            status: mh::GateStatus::Passed,
            notes: vec![],
            chain_eligible: true,
        },
        reproduction_steps: f
            .get("reproduction_steps")
            .and_then(Value::as_array)
            .map(|steps| {
                steps
                    .iter()
                    .filter_map(|s| s.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default(),
        metadata: std::collections::HashMap::new(),
    }
}

/// Runs the raw jbops findings through the gate, logging each verdict.
fn gated_findings(bid: &str, app: &Value) -> Vec<SecretFinding> {
    let raw = jbops::audit_app_security(app);
    log(format!(
        "[audit] jbops::audit_app_security → {} raw findings",
        raw.len()
    ));
    let (mut passed, mut filtered) = (0, 0);
    let mut out = Vec::new();
    for f in &raw {
        let mob = mob_finding(f, bid, passed + filtered);
        let (file, rule) = (mob.file_path.clone(), mob.rule_id.clone());
        if !matches!(
            ::engine::domain::mobhunt::validation::evaluate_gates(&mob).status,
            mh::GateStatus::Passed
        ) {
            filtered += 1;
            log(format!(
                "[gate-filtered] {file}: {rule} (Never-Submit rule applied)"
            ));
            continue;
        }
        passed += 1;
        let (tag, severity) = match json_str(f, "severity", "Low").as_str() {
            "High" | "Critical" => ("vuln-high", "High"),
            "Medium" => ("vuln-medium", "Medium"),
            _ => ("vuln-low", "Low"),
        };
        log(format!("[{tag}] [Gate✓] {file}: {rule}"));
        if !mob.impact.is_empty() {
            log(format!("[impact] {}", mob.impact));
        }
        out.push(SecretFinding {
            file,
            line: mob.line,
            rule,
            snippet: mob.snippet,
            severity,
        });
    }
    log(format!("[mobhunt] 🛡️ 7-Question Gate: {passed} validated for bounty submission, {filtered} filtered"));
    out
}

/// Adds findings not already reported for this app (deduplicated by rule).
fn commit_findings(bid: &str, new_findings: Vec<SecretFinding>, static_count: usize) {
    with_state(|a| {
        let pre_existing = a
            .findings
            .iter()
            .filter(|f| f.file.starts_with(bid))
            .count();
        for f in new_findings {
            if !a
                .findings
                .iter()
                .any(|ex| ex.rule == f.rule && ex.file.starts_with(bid))
            {
                a.findings.push(f);
            }
        }
        let total = a
            .findings
            .iter()
            .filter(|f| f.file.starts_with(bid))
            .count();
        let added = total.saturating_sub(pre_existing) + static_count;
        a.jb_console.push(format!(
            "[audit] ✓ Native MobHunt + jbops audit complete for '{bid}'"
        ));
        a.jb_console.push(format!(
            "[audit] ✓ {added} validated findings → check '🛡️ Security Findings' tab"
        ));
        a.bounty_audit_running = false;
        a.bounty_status_line =
            format!("Audit Complete: {total} validated findings • MobHunt 7-Question Gate passed");
    });
}
