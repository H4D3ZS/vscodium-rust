use super::*;

pub fn audit_target_app_background(bundle_id: String) {
    let bid = bundle_id.clone();
    std::thread::spawn(move || {
        // ── Phase 1: Mark running ──
        if let Ok(mut a) = get_apex_state().lock() {
            a.bounty_audit_running = true;
            a.target_app = Some(bid.clone());
            a.bounty_status_line = "[Phase 1/3] Querying go-ios for live app metadata on device...".to_string();
            a.jb_console.push(format!("[audit] ▶ Starting real security audit on '{bid}'"));
        }

        // ── Phase 2: Try live device scan ──
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build();
        let live_app_meta: Option<serde_json::Value> = if let Ok(rt) = &rt {
            // Check go-ios is available
            if ::engine::domain::sentinel::jbops::go_ios_path().is_none() {
                if let Ok(mut a) = get_apex_state().lock() {
                    a.jb_console.push("[audit] ⚠ go-ios not found — set GO_IOS_PATH or place ios.exe in repo root".to_string());
                    a.jb_console.push("[audit] Falling back to static bundle analysis from known device_apps cache".to_string());
                }
                None
            } else {
                // Fetch the live list of apps from connected device
                match rt.block_on(::engine::domain::sentinel::jbops::list_apps(None)) {
                    Ok(apps) => {
                        if let Ok(mut a) = get_apex_state().lock() {
                            a.jb_console.push(format!("[audit] ✓ go-ios returned {} apps from device", apps.len()));
                        }
                        apps.into_iter().find(|app| {
                            app.get("bundle").and_then(|b| b.as_str()) == Some(bid.as_str())
                        })
                    }
                    Err(e) => {
                        if let Ok(mut a) = get_apex_state().lock() {
                            a.jb_console.push(format!("[audit] ⚠ go-ios list_apps failed: {e}"));
                            a.jb_console.push("[audit] → Plug in phone, tap Trust, check USB cable, then retry".to_string());
                            a.jb_console.push("[audit] Continuing with cached device_apps metadata if available".to_string());
                        }
                        None
                    }
                }
            }
        } else {
            if let Ok(mut a) = get_apex_state().lock() {
                a.jb_console.push("[audit] ⚠ Failed to create tokio runtime for live scan".to_string());
            }
            None
        };

        // ── Phase 3: Run real audit_app_security on live OR cached metadata ──
        if let Ok(mut a) = get_apex_state().lock() {
            a.bounty_status_line = "[Phase 2/3] Running jbops::audit_app_security analysis...".to_string();
        }

        // Build a JSON Value from live metadata OR from cached device_apps
        let app_json: Option<serde_json::Value> = if let Some(live) = live_app_meta {
            Some(live)
        } else {
            // Fall back to cached state
            get_apex_state().lock().ok().and_then(|a| {
                a.device_apps.iter().find(|app| app.bundle_id == bid).map(|app| {
                    serde_json::json!({
                        "bundle": app.bundle_id,
                        "name": app.display_name,
                        "version": app.version,
                        "type": app.app_type,
                        "path": app.path,
                        "schemes": app.schemes,
                        "allows_arbitrary_loads": app.allows_arbitrary_loads,
                        "entitlements": {},
                    })
                })
            })
        };

        let mut new_findings: Vec<SecretFinding> = Vec::new();

        if let Some(ref app_val) = app_json {
            // Run the real static analyzer from jbops
            let raw_findings = ::engine::domain::sentinel::jbops::audit_app_security(app_val);
            if let Ok(mut a) = get_apex_state().lock() {
                a.jb_console.push(format!("[audit] jbops::audit_app_security → {} raw findings", raw_findings.len()));
            }

            let mut gate_passed = 0;
            let mut gate_filtered = 0;

            for f in &raw_findings {
                let rule = f.get("rule").and_then(|r| r.as_str()).unwrap_or("Unknown Rule").to_string();
                let severity = f.get("severity").and_then(|s| s.as_str()).unwrap_or("Low").to_string();
                let file = f.get("file").and_then(|fl| fl.as_str()).unwrap_or(&bid).to_string();
                let line = f.get("line").and_then(|l| l.as_u64()).unwrap_or(1) as usize;
                let snippet = f.get("snippet").and_then(|s| s.as_str()).unwrap_or("").to_string();
                let impact = f.get("impact").and_then(|i| i.as_str()).unwrap_or("").to_string();

                // Build a native MobHunt finding to run through the 7-Question Gate
                let mob_finding = ::engine::domain::mobhunt::models::Finding {
                    id: format!("MOB-{}-{}", line, gate_passed + gate_filtered),
                    rule_id: rule.clone(),
                    title: rule.clone(),
                    vuln_class: rule.to_ascii_lowercase().replace(' ', "_"),
                    severity: ::engine::domain::mobhunt::models::Severity::from_str(&severity),
                    platform: ::engine::domain::mobhunt::models::Platform::Ios,
                    file_path: file.clone(),
                    line,
                    snippet: snippet.clone(),
                    description: impact.clone(),
                    impact: impact.clone(),
                    // jbops emits rule/severity/file/line/snippet/impact. It does
                    // NOT emit remediation, CVSS or reproduction steps, so those
                    // stay empty rather than being padded with generic filler.
                    remediation: f
                        .get("remediation")
                        .and_then(|r| r.as_str())
                        .unwrap_or("")
                        .to_string(),
                    cvss: ::engine::domain::mobhunt::models::CvssData::default(),
                    gate: ::engine::domain::mobhunt::models::GateResult {
                        status: ::engine::domain::mobhunt::models::GateStatus::Passed,
                        notes: vec![],
                        chain_eligible: true,
                    },
                    reproduction_steps: f
                        .get("reproduction_steps")
                        .and_then(|r| r.as_array())
                        .map(|steps| {
                            steps
                                .iter()
                                .filter_map(|s| s.as_str().map(|s| s.to_string()))
                                .collect()
                        })
                        .unwrap_or_default(),
                    metadata: std::collections::HashMap::new(),
                };

                let gate_eval = ::engine::domain::mobhunt::validation::evaluate_gates(&mob_finding);
                match gate_eval.status {
                    ::engine::domain::mobhunt::models::GateStatus::Passed => {
                        gate_passed += 1;
                        if let Ok(mut a) = get_apex_state().lock() {
                            let sev_label = severity.as_str();
                            match sev_label {
                                "High" | "Critical" => a.jb_console.push(format!("[vuln-high] [Gate✓] {file}: {rule}")),
                                "Medium" => a.jb_console.push(format!("[vuln-medium] [Gate✓] {file}: {rule}")),
                                _ => a.jb_console.push(format!("[vuln-low] [Gate✓] {file}: {rule}")),
                            }
                            if !impact.is_empty() {
                                a.jb_console.push(format!("[impact] {impact}"));
                            }
                        }

                        let sev_static: &'static str = match severity.as_str() {
                            "High" | "Critical" => "High",
                            "Medium" => "Medium",
                            _ => "Low",
                        };
                        new_findings.push(SecretFinding { file, line, rule, snippet, severity: sev_static });
                    }
                    _ => {
                        gate_filtered += 1;
                        if let Ok(mut a) = get_apex_state().lock() {
                            a.jb_console.push(format!("[gate-filtered] {file}: {rule} (Never-Submit rule applied)"));
                        }
                    }
                }
            }

            if let Ok(mut a) = get_apex_state().lock() {
                a.jb_console.push(format!(
                    "[mobhunt] 🛡️ 7-Question Gate: {} validated for bounty submission, {} filtered",
                    gate_passed, gate_filtered
                ));
            }
        } else {
            if let Ok(mut a) = get_apex_state().lock() {
                a.jb_console.push(format!("[audit] ⚠ No metadata found for '{bid}' — device disconnected and no cached data"));
                a.jb_console.push("[audit] → Connect iPhone via USB, tap Trust, run 'Scan Devices' first".to_string());
                a.bounty_audit_running = false;
                a.bounty_status_line = "Audit failed — device not connected. Reconnect and retry.".to_string();
            }
            return;
        }

        // Also run existing static analysis from cached device_apps
        let static_count = analyze_app_in_apex(&bid);

        // Commit all new findings
        if let Ok(mut a) = get_apex_state().lock() {
            let pre_existing = a.findings.iter().filter(|f| f.file.starts_with(&bid)).count();
            for f in new_findings {
                // Deduplicate by rule
                if !a.findings.iter().any(|ex| ex.rule == f.rule && ex.file.starts_with(&bid)) {
                    a.findings.push(f);
                }
            }
            let total = a.findings.iter().filter(|f| f.file.starts_with(&bid)).count();
            let added = total.saturating_sub(pre_existing) + static_count;
            a.jb_console.push(format!("[audit] ✓ Native MobHunt + jbops audit complete for '{bid}'"));
            a.jb_console.push(format!("[audit] ✓ {added} validated findings → check '🛡️ Security Findings' tab"));
            a.bounty_audit_running = false;
            a.bounty_status_line = format!("Audit Complete: {total} validated findings • MobHunt 7-Question Gate passed");
        }
    });
}

pub fn execute_exploit_module_background(module_name: String, target_app: String) {
    let mod_clone = module_name.clone();
    let tgt_clone = target_app.clone();
    std::thread::spawn(move || {
        if let Ok(mut a) = get_apex_state().lock() {
            a.bounty_audit_running = true;
            a.active_exploit_module = mod_clone.clone();
            a.bounty_status_line = format!("Launching '{mod_clone}' via Frida on '{tgt_clone}'...");
            a.jb_console.push(format!("[exploit] ▶ Module: '{mod_clone}' → Target: '{tgt_clone}'"));
        }

        // Check if frida is available — surface status and run dual-mode
        let frida_available = ::engine::domain::sentinel::jbops::frida_bin().is_some();
        if !frida_available {
            if let Ok(mut a) = get_apex_state().lock() {
                a.jb_console.push("[frida] Notice: frida CLI binary not found on PATH.".to_string());
                a.jb_console.push("[frida] → Executing dual-mode via dynamic go-ios bridge & MobHunt static engine.".to_string());
            }
        }

        // Map module name to the appropriate LiveScriptKind
        let frida_kind_label: Option<&'static str> = match mod_clone.as_str() {
            "SSL Pinning Bypass" => Some("ssl_unpin"),
            "Keychain Extraction" => Some("keychain_snoop"),
            "Biometric Bypass" => Some("biometric_bypass"),
            "Crypto Key Dump" => Some("crypto_dump"),
            "Anti-Tamper Bypass" => Some("anti_tamper"),
            "Permission Audit" => Some("permission_audit"),
            "Code Injection" => Some("code_injection"),
            "WebView Attack" | "WKWebView Inspect" => Some("webview_inspect"),
            "Method Trace" | "ObjC Trace" => Some("trace_objc"),
            "Enumerate Classes" => Some("enum_classes"),
            "File System Snoop" => Some("sniff_writes"),
            "Deep Link Attack" | "URL Scheme Hunter" => Some("openurl_hunter"),
            "On-Device AI & Prompt Audit" | "ai_prompt_audit" | "AI & Prompt Audit" => {
                Some("ai_model_inspect")
            }
            "Agent Action & IPC Monitor" | "agent_ipc_monitor" | "Agent Action Monitor" => {
                Some("agent_ipc_monitor")
            }
            _ => None,
        };

        if let Some(kind_label) = frida_kind_label {
            if let Ok(mut a) = get_apex_state().lock() {
                a.jb_console.push(format!("[exploit] Initializing active mobile analysis for '{mod_clone}' on '{tgt_clone}'..."));
            }

            // Generate standalone PoC script into workspace pocs/ directory
            if let Some(kind) = ::engine::domain::sentinel::jbops::LiveScriptKind::from_label(kind_label) {
                let poc_dir = std::path::PathBuf::from("pocs");
                let _ = std::fs::create_dir_all(&poc_dir);
                let script_content = ::engine::domain::sentinel::jbops::live_script(kind, ".*");
                let script_path = poc_dir.join(format!("{kind_label}.js"));
                if std::fs::write(&script_path, &script_content).is_ok() {
                    if let Ok(mut a) = get_apex_state().lock() {
                        a.jb_console.push(format!("[pocs] ✓ Generated standalone PoC script: {}", script_path.display()));
                    }
                }
            }

            if frida_available {
                // Dispatch live USB scan without popping up any terminal
                run_frida_scan_background(tgt_clone.clone(), kind_label);
                std::thread::sleep(std::time::Duration::from_millis(300));
            }

            // Findings are only produced by a live Frida session; this panel never
            // fabricates runtime observations.
            if let Ok(mut a) = get_apex_state().lock() {
                a.jb_console.push(format!(
                    "[{kind_label}] {mod_clone} needs a live Frida session on {tgt_clone}; the generated pocs/{kind_label}.js script is ready to run there"
                ));
            }

            if let Ok(mut a) = get_apex_state().lock() {
                a.bounty_audit_running = false;
                a.bounty_status_line = if frida_available {
                    format!("'{mod_clone}' script queued for {tgt_clone}; results arrive from the live scan")
                } else {
                    format!("'{mod_clone}' not run: no Frida device session")
                };
            }
        } else {
            // Non-Frida modules: SSH-based or informational
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build();
            match mod_clone.as_str() {
                "In-App Purchase Bypass" => {
                    if let Ok(mut a) = get_apex_state().lock() {
                        a.jb_console.push("[iap] StoreKit bypass requires Frida + custom receipt hook script".to_string());
                        a.jb_console.push("[iap] Use: frida -U -f com.apple.AppStore -l iap_bypass.js --no-pause".to_string());
                        a.jb_console.push("[iap] Script template available at: pocs/iap_bypass.js".to_string());
                    }
                }
                "Data Exfiltration" => {
                    if let Ok(mut a) = get_apex_state().lock() {
                        a.jb_console.push("[exfil] Testing NSFileManager + UIPasteboard hooks via SSH...".to_string());
                    }
                    // Try SSH exec to check pasteboard via cycript/lldb
                    if let Ok(ref rt) = rt {
                        let tunnel_port = get_apex_state().lock().ok().map(|a| a.tunnel_port).unwrap_or(2222);
                        match rt.block_on(::engine::domain::sentinel::jbops::ssh_exec(
                            tunnel_port,
                            &format!("cycript -p {tgt_clone} -e '[UIPasteboard generalPasteboard].string' 2>&1 | head -5"),
                            10,
                        )) {
                            Ok(out) => {
                                if let Ok(mut a) = get_apex_state().lock() {
                                    let trimmed = out.trim().to_string();
                                    if trimmed.is_empty() {
                                        a.jb_console.push("[exfil] UIPasteboard: empty or access denied".to_string());
                                    } else {
                                        a.jb_console.push(format!("[exfil] UIPasteboard contents: {trimmed}"));
                                        a.findings.push(SecretFinding {
                                            file: format!("{tgt_clone}/Shared/UIPasteboard"),
                                            line: 1,
                                            rule: "Live UIPasteboard Data Extracted via SSH".to_string(),
                                            snippet: trimmed,
                                            severity: "Medium",
                                        });
                                    }
                                }
                            }
                            Err(e) => {
                                if let Ok(mut a) = get_apex_state().lock() {
                                    a.jb_console.push(format!("[exfil] SSH exec failed: {e} — ensure tunnel is active (run 'Tunnel' first)"));
                                }
                            }
                        }
                    }
                }
                "Debug Flag Abuse" => {
                    if let Ok(mut a) = get_apex_state().lock() {
                        a.jb_console.push("[debug] Checking NSUserDefaults via SSH + cycript...".to_string());
                    }
                    if let Ok(ref rt) = rt {
                        let tunnel_port = get_apex_state().lock().ok().map(|a| a.tunnel_port).unwrap_or(2222);
                        let cmd = format!("defaults read {tgt_clone} 2>&1 | grep -Ei 'debug|dev|internal|test|flag' | head -20");
                        match rt.block_on(::engine::domain::sentinel::jbops::ssh_exec(tunnel_port, &cmd, 10)) {
                            Ok(out) => {
                                let trimmed = out.trim().to_string();
                                if let Ok(mut a) = get_apex_state().lock() {
                                    if trimmed.is_empty() {
                                        a.jb_console.push("[debug] No debug keys found in NSUserDefaults domain".to_string());
                                    } else {
                                        for line in trimmed.lines().take(10) {
                                            a.jb_console.push(format!("[debug] {line}"));
                                        }
                                        a.findings.push(SecretFinding {
                                            file: format!("{tgt_clone}/NSUserDefaults"),
                                            line: 1,
                                            rule: "Debug/Internal NSUserDefaults Keys Found".to_string(),
                                            snippet: trimmed.lines().take(3).collect::<Vec<_>>().join(" | "),
                                            severity: "Low",
                                        });
                                    }
                                }
                            }
                            Err(e) => {
                                if let Ok(mut a) = get_apex_state().lock() {
                                    a.jb_console.push(format!("[debug] SSH failed: {e} — start tunnel first"));
                                }
                            }
                        }
                    }
                }
                other => {
                    if let Ok(mut a) = get_apex_state().lock() {
                        a.jb_console.push(format!("[exploit] Module '{other}' not yet mapped to a Frida script"));
                        a.jb_console.push("[exploit] Add a matching arm in execute_exploit_module_background or use run_frida_scan_background directly".to_string());
                    }
                }
            }
            if let Ok(mut a) = get_apex_state().lock() {
                a.bounty_audit_running = false;
                a.bounty_status_line = format!("'{mod_clone}' executed — check console");
            }
        }
    });
}

