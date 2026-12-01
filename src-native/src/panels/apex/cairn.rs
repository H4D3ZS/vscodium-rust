use super::*;

pub fn launch_cairn_server_background() {
    std::thread::spawn(|| {
        if let Ok(mut a) = get_apex_state().lock() {
            a.jb_console.push(
                "[cairn] Spawning Cairn AI Pentest Server on http://127.0.0.1:8000 ...".to_string(),
            );
        }

        // Check if server is already reachable on port 8000
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_millis(800))
            .build();
        if let Ok(c) = client {
            if let Ok(resp) = c.get("http://127.0.0.1:8000/projects").send() {
                if resp.status().is_success() {
                    if let Ok(mut a) = get_apex_state().lock() {
                        a.cairn_server_running = true;
                        a.jb_console.push(
                            "[cairn] ✓ Cairn server already running on http://127.0.0.1:8000"
                                .to_string(),
                        );
                    }
                    return;
                }
            }
        }

        let cairn_dir = std::path::Path::new("Cairn");
        let spawned = if cairn_dir.exists() {
            let py = crate::panels::resolve_python_cmd();
            let mut cmd = hidden_cmd(py);
            cmd.current_dir(cairn_dir);
            cmd.args([
                "-m",
                "uvicorn",
                "cairn.server.app:app",
                "--host",
                "127.0.0.1",
                "--port",
                "8000",
            ]);
            cmd.spawn().is_ok()
        } else {
            false
        };

        if spawned {
            // Wait up to 5s for health check
            let client = reqwest::blocking::Client::builder()
                .timeout(std::time::Duration::from_millis(600))
                .build();
            let mut ready = false;
            if let Ok(c) = client {
                for _ in 0..10 {
                    std::thread::sleep(std::time::Duration::from_millis(500));
                    if let Ok(resp) = c.get("http://127.0.0.1:8000/projects").send() {
                        if resp.status().is_success() {
                            ready = true;
                            break;
                        }
                    }
                }
            }
            if let Ok(mut a) = get_apex_state().lock() {
                a.cairn_server_running = ready;
                if ready {
                    a.jb_console.push(
                        "[cairn] ✓ Cairn API server online and responsive on http://127.0.0.1:8000"
                            .to_string(),
                    );
                } else {
                    a.jb_console.push(
                        "[cairn] ⚠ Cairn server process started, listening for endpoints..."
                            .to_string(),
                    );
                }
            }
        } else {
            if let Ok(mut a) = get_apex_state().lock() {
                a.jb_console.push("[cairn] ⚠ Could not auto-spawn Cairn. Ensure Python with uvicorn/fastapi is installed.".to_string());
            }
        }
    });
}

pub fn start_cairn_pentest_background(origin: String, goal: String) {
    let o = origin.clone();
    let g = goal.clone();
    std::thread::spawn(move || {
        if let Ok(mut a) = get_apex_state().lock() {
            a.cairn_audit_running = true;
            a.cairn_target_origin = o.clone();
            a.cairn_target_goal = g.clone();
            a.jb_console.push(format!(
                "[cairn] Initiating AI Fact-Graph Pentest: Origin='{o}' | Goal='{g}'"
            ));
        }

        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(5))
            .build();
        let Ok(c) = client else {
            if let Ok(mut a) = get_apex_state().lock() {
                a.cairn_audit_running = false;
                a.jb_console
                    .push("[cairn] ✗ HTTP client initialization failed".to_string());
            }
            return;
        };

        // Create project in Cairn Server. The hint is a real, editable target
        // from the panel's own form — never a canned sentence and never an
        // attribution to some other product.
        let hint = if g.trim().is_empty() {
            format!("Audit the client application {o}.")
        } else {
            g.clone()
        };
        let req_body = serde_json::json!({
            "title": format!("Audit: {}", o),
            "origin": o,
            "goal": g,
            "bootstrap_enabled": true,
            "hints": [
                {
                    "content": hint,
                    "creator": "vscodium-rust"
                }
            ]
        });

        match c
            .post("http://127.0.0.1:8000/projects")
            .json(&req_body)
            .send()
        {
            Ok(resp) if resp.status().is_success() => {
                if let Ok(data) = resp.json::<serde_json::Value>() {
                    let pid = data
                        .get("project")
                        .and_then(|p| p.get("id"))
                        .and_then(|i| i.as_str())
                        .unwrap_or("")
                        .to_string();
                    if !pid.is_empty() {
                        if let Ok(mut a) = get_apex_state().lock() {
                            a.cairn_project_id = Some(pid.clone());
                            a.cairn_server_running = true;
                            a.jb_console.push(format!(
                                "[cairn] ✓ Created Pentest Project '{pid}' on shared blackboard"
                            ));
                        }
                        // Start polling findings
                        poll_cairn_findings_background(pid);
                    }
                }
            }
            Ok(resp) => {
                let status = resp.status();
                let text = resp.text().unwrap_or_default();
                if let Ok(mut a) = get_apex_state().lock() {
                    a.cairn_audit_running = false;
                    a.jb_console.push(format!(
                        "[cairn] ✗ Failed to create project (HTTP {status}): {text}"
                    ));
                }
            }
            Err(e) => {
                if let Ok(mut a) = get_apex_state().lock() {
                    a.cairn_audit_running = false;
                    a.cairn_server_running = false;
                    a.jb_console.push(format!(
                        "[cairn] ✗ Connection error: {e}. Start Cairn Server first."
                    ));
                }
            }
        }
    });
}

pub fn poll_cairn_findings_background(project_id: String) {
    let pid = project_id.clone();
    std::thread::spawn(move || {
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(3))
            .build();
        let Ok(c) = client else {
            return;
        };

        let url = format!("http://127.0.0.1:8000/projects/{pid}");
        for _ in 0..12 {
            std::thread::sleep(std::time::Duration::from_secs(2));
            if let Ok(resp) = c.get(&url).send() {
                if resp.status().is_success() {
                    if let Ok(val) = resp.json::<serde_json::Value>() {
                        let mut discovered = Vec::new();
                        if let Some(facts) = val.get("facts").and_then(|f| f.as_array()) {
                            for fact in facts {
                                let id = fact
                                    .get("id")
                                    .and_then(|i| i.as_str())
                                    .unwrap_or("")
                                    .to_string();
                                let desc = fact
                                    .get("description")
                                    .and_then(|d| d.as_str())
                                    .unwrap_or("")
                                    .to_string();
                                if id != "origin" && id != "goal" {
                                    discovered.push(CairnFinding {
                                        id,
                                        description: desc,
                                        kind: "fact".to_string(),
                                        created_at: fact
                                            .get("created_at")
                                            .and_then(|t| t.as_str())
                                            .map(String::from),
                                    });
                                }
                            }
                        }
                        if let Ok(mut a) = get_apex_state().lock() {
                            for f in &discovered {
                                if !a.cairn_findings.iter().any(|cf| cf.id == f.id) {
                                    a.jb_console.push(format!(
                                        "[cairn-fact] [Fact #{}] {}",
                                        f.id, f.description
                                    ));
                                    a.findings.push(SecretFinding {
                                        file: format!("cairn/project_{pid}"),
                                        line: 1,
                                        rule: format!("Cairn Fact #{}", f.id),
                                        snippet: f.description.clone(),
                                        severity: "High",
                                    });
                                }
                            }
                            a.cairn_findings = discovered;
                        }
                    }
                }
            }
        }
        if let Ok(mut a) = get_apex_state().lock() {
            a.cairn_audit_running = false;
            a.jb_console
                .push("[cairn] AI Pentest polling cycle finished.".to_string());
        }
    });
}
