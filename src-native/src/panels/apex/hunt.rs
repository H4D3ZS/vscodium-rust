use super::*;

/// One-click "Full Hunt" for a target app: chains the existing pipeline —
/// static security audit → Frida live scans (SSL unpin, keychain snoop) →
/// bundle dump to `.ipa` → draft report — streaming each stage to the Ops
/// Console. Best-effort per stage: a failure logs and moves on so the rest of
/// the hunt still completes and a triage report is still written.
pub fn full_hunt_background(bundle_id: String) {
    let bid = bundle_id.clone();
    std::thread::spawn(move || {
        let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
            Ok(r) => r,
            Err(e) => {
                if let Ok(mut a) = get_apex_state().lock() {
                    a.jb_console.push(format!("[full-hunt] runtime error: {e}"));
                }
                return;
            }
        };

        if let Ok(mut a) = get_apex_state().lock() {
            a.bounty_audit_running = true;
            a.target_app = Some(bid.clone());
            a.bounty_status_line = format!("Full Hunt: static → frida → dump → report ({bid})");
            a.jb_console.push(format!("[full-hunt] ▶ Full Hunt started on '{bid}'"));
            a.jb_console.push("[full-hunt] Stage 1/4 — static security audit...".to_string());
        }

        // Stage 1: static audit (reuses the existing audit pipeline; it owns its
        // own thread and clears `bounty_audit_running` when done, so we wait).
        audit_target_app_background(bid.clone());
        let mut waited_secs = 0u32;
        loop {
            if !get_apex_state().lock().map(|a| a.bounty_audit_running).unwrap_or(false) {
                break;
            }
            if waited_secs >= 180 { break; } // hard cap — don't wedge the hunt
            std::thread::sleep(std::time::Duration::from_millis(500));
            waited_secs += 1;
        }

        if let Ok(mut a) = get_apex_state().lock() {
            a.jb_console.push("[full-hunt] Stage 2/4 — Frida SSL unpin + keychain snoop...".to_string());
        }

        // Stage 2: Frida live scans (best-effort; frida may be absent on jailed devices).
        for kind in ["ssl_unpin", "keychain_snoop"] {
            let Some(kind_enum) = ::engine::domain::sentinel::jbops::LiveScriptKind::from_label(kind)
            else {
                continue;
            };
            match rt.block_on(::engine::domain::sentinel::jbops::frida_run(&bid, kind_enum, ".*")) {
                Ok(res) => {
                    let ev = res.get("events").and_then(|e| e.as_array()).map(|x| x.len()).unwrap_or(0);
                    if let Ok(mut a) = get_apex_state().lock() {
                        a.jb_console.push(format!("[full-hunt]   frida-{kind} ✓ ({ev} events)"));
                    }
                }
                Err(e) => {
                    if let Ok(mut a) = get_apex_state().lock() {
                        a.jb_console.push(format!("[full-hunt]   frida-{kind} skipped: {}", short_err(&e.to_string())));
                    }
                }
            }
        }

        // Stage 3: dump the installed bundle to an .ipa for static re-analysis.
        let (udid, local_port) = {
            let a = get_apex_state().lock().unwrap_or_else(|p| p.into_inner());
            (a.selected_udid.clone(), 2222u16)
        };
        if let Some(udid) = udid {
            if let Ok(mut a) = get_apex_state().lock() {
                a.jb_console.push("[full-hunt] Stage 3/4 — dumping bundle → .ipa...".to_string());
            }
            let out_dir = std::env::current_dir()
                .unwrap_or_else(|_| std::path::PathBuf::from("."))
                .join("work_dir")
                .join("uploads");
            let _ = std::fs::create_dir_all(&out_dir);
            match rt.block_on(::engine::domain::sentinel::jbops::dump_to_ipa(&udid, &bid, local_port, &out_dir)) {
                Ok(p) => {
                    if let Ok(mut a) = get_apex_state().lock() {
                        a.jb_console.push(format!("[full-hunt]   ✓ ipa at {}", p.display()));
                    }
                }
                Err(e) => {
                    if let Ok(mut a) = get_apex_state().lock() {
                        a.jb_console.push(format!("[full-hunt]   dump skipped: {}", short_err(&e.to_string())));
                    }
                }
            }
        } else {
            if let Ok(mut a) = get_apex_state().lock() {
                a.jb_console.push("[full-hunt] Stage 3/4 — no device selected, skipping bundle dump".to_string());
            }
        }

        // Stage 4: write a triage draft report from whatever the audit surfaced.
        let (crit, high, med, low) = {
            let a = get_apex_state().lock().unwrap_or_else(|p| p.into_inner());
            let mut c = 0u32; let mut h = 0u32; let mut m = 0u32; let mut l = 0u32;
            for f in &a.findings {
                match f.severity.to_lowercase().as_str() {
                    "critical" => c += 1,
                    "high" => h += 1,
                    "medium" | "med" => m += 1,
                    _ => l += 1,
                }
            }
            (c, h, m, l)
        };
        let total = crit + high + med + low;
        let severity = if crit > 0 { "high" } else if high > 0 { "medium" } else if total > 0 { "low" } else { "info" };
        let work_dir = std::env::current_dir()
            .unwrap_or_else(|_| std::path::PathBuf::from("."))
            .join("work_dir");
        let mut input = ::engine::domain::sentinel::report::ReportInput::new(
            &format!("Full Hunt — {}", bid),
            &bid,
            severity,
        );
        input.description = format!(
            "Automated full-hunt triage for `{bid}`: static security audit + Frida live scans \
             (SSL unpin, keychain snoop) + bundle dump. Findings surfaced: {} critical, {} high, \
             {} medium, {} low. Detailed findings are in the Ops Console log and the dumped bundle \
             under work_dir/uploads. Enrich with a reproducer and remediation before submitting.",
            crit, high, med, low
        );
        input.remediation = "Review each finding below for a concrete fix; for mobile apps this typically \
            means: pin certificates with a strong anchor, move secrets out of the Keychain/sandbox into a \
            secure enclave, and validate deep-link handling."
            .to_string();
        match ::engine::domain::sentinel::report::write_report(
            &work_dir,
            ::engine::domain::sentinel::report::ReportPlatform::HackerOne,
            &input,
        ) {
            Ok(p) => {
                if let Ok(mut a) = get_apex_state().lock() {
                    a.jb_console.push(format!("[full-hunt] Stage 4/4 ✓ triage report: {}", p.display()));
                    a.bounty_status_line = format!("Full Hunt complete ({total} findings) — report written");
                }
            }
            Err(e) => {
                if let Ok(mut a) = get_apex_state().lock() {
                    a.jb_console.push(format!("[full-hunt] report write failed: {e}"));
                    a.bounty_status_line = format!("Full Hunt complete ({total} findings) — no report");
                }
            }
        }
        if let Ok(mut a) = get_apex_state().lock() {
            a.bounty_audit_running = false;
        }
    });
}

