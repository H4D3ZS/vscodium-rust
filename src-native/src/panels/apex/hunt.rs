use super::*;
use ::engine::domain::sentinel::{jbops, report};

type Rt = tokio::runtime::Runtime;

fn work_dir() -> std::path::PathBuf {
    std::env::current_dir()
        .unwrap_or_else(|_| std::path::PathBuf::from("."))
        .join("work_dir")
}

/// One-click "Full Hunt" for a target app: chains the existing pipeline —
/// static security audit → Frida live scans (SSL unpin, keychain snoop) →
/// bundle dump to `.ipa` → draft report — streaming each stage to the Ops
/// Console. Best-effort per stage: a failure logs and moves on so the rest of
/// the hunt still completes and a triage report is still written.
pub fn full_hunt_background(bid: String) {
    std::thread::spawn(move || {
        let rt = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(r) => r,
            Err(e) => return log(format!("[full-hunt] runtime error: {e}")),
        };
        with_state(|a| {
            a.bounty_audit_running = true;
            a.target_app = Some(bid.clone());
            a.bounty_status_line = format!("Full Hunt: static → frida → dump → report ({bid})");
            a.jb_console
                .push(format!("[full-hunt] ▶ Full Hunt started on '{bid}'"));
            a.jb_console
                .push("[full-hunt] Stage 1/4 — static security audit...".to_string());
        });
        stage_audit(&bid);
        stage_frida(&rt, &bid);
        stage_dump(&rt, &bid);
        stage_report(&bid);
        with_state(|a| a.bounty_audit_running = false);
    });
}

/// Reuses the audit pipeline; it owns its own thread and clears `bounty_audit_running`
/// when done, so wait (hard cap of 180 polls so a wedged audit cannot wedge the hunt).
fn stage_audit(bid: &str) {
    audit_target_app_background(bid.to_string());
    for _ in 0..180 {
        if !get_apex_state()
            .lock()
            .map(|a| a.bounty_audit_running)
            .unwrap_or(false)
        {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
}

/// Frida live scans, best-effort (frida may be absent on jailed devices).
fn stage_frida(rt: &Rt, bid: &str) {
    log("[full-hunt] Stage 2/4 — Frida SSL unpin + keychain snoop...");
    for kind in ["ssl_unpin", "keychain_snoop"] {
        let Some(kind_enum) = jbops::LiveScriptKind::from_label(kind) else {
            continue;
        };
        match rt.block_on(jbops::frida_run(bid, kind_enum, ".*")) {
            Ok(res) => {
                let ev = res
                    .get("events")
                    .and_then(|e| e.as_array())
                    .map_or(0, |x| x.len());
                log(format!("[full-hunt]   frida-{kind} ✓ ({ev} events)"));
            }
            Err(e) => log(format!(
                "[full-hunt]   frida-{kind} skipped: {}",
                short_err(&e.to_string())
            )),
        }
    }
}

/// Dumps the installed bundle to an `.ipa` for static re-analysis.
fn stage_dump(rt: &Rt, bid: &str) {
    let udid = get_apex_state()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .selected_udid
        .clone();
    let Some(udid) = udid else {
        return log("[full-hunt] Stage 3/4 — no device selected, skipping bundle dump");
    };
    log("[full-hunt] Stage 3/4 — dumping bundle → .ipa...");
    let out_dir = work_dir().join("uploads");
    let _ = std::fs::create_dir_all(&out_dir);
    match rt.block_on(jbops::dump_to_ipa(&udid, bid, 2222, &out_dir)) {
        Ok(p) => log(format!("[full-hunt]   ✓ ipa at {}", p.display())),
        Err(e) => log(format!(
            "[full-hunt]   dump skipped: {}",
            short_err(&e.to_string())
        )),
    }
}

/// Findings per severity: (critical, high, medium, low).
fn severity_counts() -> (u32, u32, u32, u32) {
    let a = get_apex_state().lock().unwrap_or_else(|p| p.into_inner());
    let mut n = (0, 0, 0, 0);
    for f in &a.findings {
        match f.severity.to_lowercase().as_str() {
            "critical" => n.0 += 1,
            "high" => n.1 += 1,
            "medium" | "med" => n.2 += 1,
            _ => n.3 += 1,
        }
    }
    n
}

/// Writes a HackerOne-style triage draft from whatever the audit surfaced.
fn stage_report(bid: &str) {
    let (crit, high, med, low) = severity_counts();
    let total = crit + high + med + low;
    let severity = if crit > 0 {
        "high"
    } else if high > 0 {
        "medium"
    } else if total > 0 {
        "low"
    } else {
        "info"
    };
    let mut input = report::ReportInput::new(&format!("Full Hunt — {bid}"), bid, severity);
    input.description = format!(
        "Automated full-hunt triage for `{bid}`: static security audit + Frida live scans \
         (SSL unpin, keychain snoop) + bundle dump. Findings surfaced: {crit} critical, {high} high, \
         {med} medium, {low} low. Detailed findings are in the Ops Console log and the dumped bundle \
         under work_dir/uploads. Enrich with a reproducer and remediation before submitting."
    );
    input.remediation = "Review each finding below for a concrete fix; for mobile apps this typically \
        means: pin certificates with a strong anchor, move secrets out of the Keychain/sandbox into a \
        secure enclave, and validate deep-link handling."
        .to_string();
    match report::write_report(&work_dir(), report::ReportPlatform::HackerOne, &input) {
        Ok(p) => with_state(|a| {
            a.jb_console.push(format!(
                "[full-hunt] Stage 4/4 ✓ triage report: {}",
                p.display()
            ));
            a.bounty_status_line =
                format!("Full Hunt complete ({total} findings) — report written");
        }),
        Err(e) => with_state(|a| {
            a.jb_console
                .push(format!("[full-hunt] report write failed: {e}"));
            a.bounty_status_line = format!("Full Hunt complete ({total} findings) — no report");
        }),
    }
}
