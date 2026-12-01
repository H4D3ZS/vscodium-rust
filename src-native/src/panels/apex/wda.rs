use super::*;

/// The `go-ios forward` child; one at a time, ended by a new forward or mirror stop.
pub(super) static WDA_FORWARD: ProcessSession = ProcessSession::new();

pub fn start_wda_forward_background(udid: String) {
    let generation = WDA_FORWARD.restart();
    std::thread::spawn(move || {
        if let Ok(mut a) = get_apex_state().lock() {
            if !WDA_FORWARD.is_current(generation) {
                return;
            }
            a.wda_forwarded = true;
            a.jb_console.push(format!(
                "[wda] forwarding 127.0.0.1:8100 -> :8100 for AppiumWebDriverAgent ({udid})..."
            ));
        }
        if let Some(go_ios) = ::engine::domain::sentinel::jbops::go_ios_path() {
            let mut cmd = hidden_cmd(go_ios);
            cmd.args(["forward", "8100", "8100", "--udid", &udid]);
            if let Ok(child) = cmd.spawn() {
                WDA_FORWARD.adopt(generation, child);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(800));
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(2))
            .build();
        if let Ok(c) = client {
            if let Ok(res) = c.get("http://127.0.0.1:8100/status").send() {
                if res.status().is_success() {
                    if let Ok(json) = res.json::<serde_json::Value>() {
                        let sess = json["sessionId"].as_str().map(|s| s.to_string());
                        if let Ok(mut a) = get_apex_state().lock() {
                            a.wda_session_id = sess.clone();
                            a.jb_console.push(format!(
                                "[wda] ✓ AppiumWebDriverAgent active: session {:?}",
                                sess
                            ));
                        }
                    }
                }
            }
        }
    });
}

// ─────────────────────────────────────────────────────────────────────────────
// Cairn AI Pentest Engine Integration (Blackboard Architecture)
// ─────────────────────────────────────────────────────────────────────────────

pub fn install_wda_to_device_background(udid: String) {
    let u = udid.clone();
    std::thread::spawn(move || {
        if let Ok(mut a) = get_apex_state().lock() {
            a.jb_console.push(format!(
                "[wda-install] Deploying WebDriverAgent to physical device ({u})..."
            ));
        }

        // Look for common WDA ipa locations
        let candidates = [
            std::path::PathBuf::from("WebDriverAgentRunner.ipa"),
            std::path::PathBuf::from("binaries/WebDriverAgentRunner.ipa"),
            std::path::PathBuf::from("resources/WebDriverAgentRunner.ipa"),
        ];
        let wda_ipa = candidates.into_iter().find(|p| p.exists());

        if let Some(ipa_path) = wda_ipa {
            if let Some(go_ios) = ::engine::domain::sentinel::jbops::go_ios_path() {
                let mut cmd = hidden_cmd(go_ios);
                cmd.args([
                    "install",
                    "--path",
                    &ipa_path.to_string_lossy(),
                    "--udid",
                    &u,
                ]);
                let out = cmd.output();
                if let Ok(o) = out {
                    if o.status.success() {
                        if let Ok(mut a) = get_apex_state().lock() {
                            a.jb_console.push("[wda-install] ✓ WebDriverAgentRunner installed successfully on iOS device".to_string());
                        }
                    } else {
                        let err = String::from_utf8_lossy(&o.stderr);
                        if let Ok(mut a) = get_apex_state().lock() {
                            a.jb_console
                                .push(format!("[wda-install] ✗ Install returned non-zero: {err}"));
                        }
                    }
                }
            }
        } else {
            if let Ok(mut a) = get_apex_state().lock() {
                a.jb_console.push("[wda-install] Notice: WebDriverAgentRunner.ipa not found in repo root or binaries/".to_string());
                a.jb_console.push("[wda-install] Place WebDriverAgentRunner.ipa in workspace root to enable 1-click install".to_string());
            }
        }
    });
}

pub fn inspect_wda_ui_hierarchy_background(udid: String) {
    std::thread::spawn(move || {
        if let Ok(mut a) = get_apex_state().lock() {
            a.jb_console.push(format!(
                "[wda] querying UI accessibility hierarchy from AppiumWebDriverAgent ({udid})..."
            ));
        }
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(3))
            .build();
        let mut dumped = false;
        if let Ok(c) = client {
            if let Ok(res) = c.get("http://127.0.0.1:8100/source?format=json").send() {
                if res.status().is_success() {
                    if let Ok(text) = res.text() {
                        dumped = true;
                        if let Ok(mut a) = get_apex_state().lock() {
                            a.wda_last_ui_dump = Some(text.clone());
                            a.jb_console.push(format!(
                                "[wda] ✓ UI tree captured: {} bytes JSON from AppiumWebDriverAgent",
                                text.len()
                            ));
                            a.findings.push(SecretFinding {
                                file: "wda_ui_tree.json".to_string(),
                                line: 1,
                                rule: "Appium WDA Accessibility Hierarchy".to_string(),
                                snippet: format!(
                                    "Extracted {} bytes UI tree with visible & hidden elements",
                                    text.len()
                                ),
                                severity: "Info",
                            });
                        }
                    }
                }
            }
        }
        if !dumped {
            if let Ok(mut a) = get_apex_state().lock() {
                a.jb_console.push("[wda] Notice: No active WDA session on port 8100. Ensure WebDriverAgent is running on the device.".to_string());
            }
        }
    });
}
