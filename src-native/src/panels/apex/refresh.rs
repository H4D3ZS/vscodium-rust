use super::*;

pub fn trigger_device_refresh() {
    std::thread::spawn(move || {
        if let Ok(mut a) = get_apex_state().lock() {
            a.is_scanning_devices = true;
            a.jb_console.push("[scan] probing USB mux and go-ios for connected devices...".to_string());
        }
        
        let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
            Ok(r) => r,
            Err(e) => {
                if let Ok(mut a) = get_apex_state().lock() {
                    a.is_scanning_devices = false;
                    a.jb_console.push(format!("[scan] error creating runtime: {e}"));
                }
                return;
            }
        };

        let devs_res = rt.block_on(::engine::domain::sentinel::jbops::list_devices());
        let mut found_devices = Vec::new();
        let mut first_udid = None;

        match devs_res {
            Ok(rows) => {
                for r in rows {
                    let udid = r.get("udid").and_then(|u| u.as_str()).unwrap_or("").to_string();
                    let name = r.get("devicename").or_else(|| r.get("name"))
                        .and_then(|n| n.as_str()).unwrap_or("iPhone").to_string();
                    let model = r.get("model").and_then(|m| m.as_str()).unwrap_or("iOS Device").to_string();
                    let ios_ver = r.get("ios_version").and_then(|v| v.as_str()).unwrap_or("").to_string();
                    let conn = r.get("connection").and_then(|c| c.as_str()).unwrap_or("USB").to_string();
                    if !udid.is_empty() {
                        if first_udid.is_none() {
                            first_udid = Some(udid.clone());
                        }
                        found_devices.push(IPhoneDeviceInfo {
                            udid,
                            name,
                            model,
                            ios_version: ios_ver,
                            connection: format!("{conn} (usbmuxd)"),
                        });
                    }
                }
            }
            Err(e) => {
                if let Ok(mut a) = get_apex_state().lock() {
                    a.jb_console.push(format!("[scan] device listing notice: {e}"));
                }
            }
        }

        let target_udid = first_udid.clone();
        let apps_res = rt.block_on(::engine::domain::sentinel::jbops::list_apps(target_udid.as_deref()));
        let mut found_apps = Vec::new();

        if let Ok(app_rows) = apps_res {
            for a in app_rows {
                let bundle = a.get("bundle").and_then(|b| b.as_str()).unwrap_or("").to_string();
                if bundle.is_empty() {
                    continue;
                }
                let name = a.get("name").and_then(|n| n.as_str()).unwrap_or(&bundle).to_string();
                let version = a.get("version").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let app_type = a.get("type").and_then(|t| t.as_str()).unwrap_or("User").to_string();
                let path = a.get("path").and_then(|p| p.as_str()).unwrap_or("").to_string();
                let mut schemes = Vec::new();
                if let Some(sc_arr) = a.get("schemes").and_then(|s| s.as_array()) {
                    for sc in sc_arr {
                        if let Some(s) = sc.as_str() {
                            schemes.push(s.to_string());
                        }
                    }
                }
                let allows_arbitrary = a.get("allows_arbitrary_loads").and_then(|b| b.as_bool()).unwrap_or(false);

                found_apps.push(IPhoneAppInfo {
                    bundle_id: bundle,
                    display_name: name,
                    version,
                    app_type,
                    path,
                    schemes,
                    allows_arbitrary_loads: allows_arbitrary,
                });
            }
        }

        let tunnel_reachable = rt.block_on(::engine::domain::sentinel::jbops::is_port_reachable(2222));
        let frida_path = ::engine::domain::sentinel::jbops::frida_bin();
        let go_ios_path = ::engine::domain::sentinel::jbops::go_ios_path();

        if let Ok(mut a) = get_apex_state().lock() {
            a.is_scanning_devices = false;
            a.tunnel_port_reachable = tunnel_reachable;
            a.frida_available = frida_path.is_some();
            a.go_ios_available = go_ios_path.is_some();

            if let Some(ref gp) = go_ios_path {
                a.jb_console.push(format!("[toolchain] ✓ go-ios toolchain ready: {}", gp.display()));
            } else {
                a.jb_console.push("[toolchain] [!] go-ios binary missing (place ios.exe in workspace root)".to_string());
            }

            if let Some(ref fp) = frida_path {
                a.jb_console.push(format!("[toolchain] ✓ Frida CLI ready: {fp}"));
            } else {
                a.jb_console.push("[toolchain] [!] Frida Tools Missing (Run: pip install frida-tools)".to_string());
            }

            let t_port = a.tunnel_port;
            if tunnel_reachable {
                a.jb_console.push(format!("[tunnel] ✓ SSH tunnel reachable on 127.0.0.1:{t_port}"));
            } else {
                a.jb_console.push(format!("[tunnel] [-] SSH tunnel port {t_port} closed (OpenSSH unreachable — click 'Tunnel' after connecting device)"));
            }

            if !found_devices.is_empty() {
                a.jb_console.push(format!("[scan] detected {} iOS device(s)", found_devices.len()));
                for d in &found_devices {
                    a.jb_console.push(format!("[device] {} — {} ({})", d.name, d.model, d.udid));
                }
                a.connected_devices = found_devices;
                if a.selected_udid.is_none() {
                    a.selected_udid = first_udid;
                }
                a.bounty_status_line = format!("Device online: {}", a.connected_devices[0].name);
            } else {
                a.connected_devices.clear();
                a.selected_udid = None;
                a.device_apps.clear();
                a.jb_console.push("[scan] [-] No iOS devices detected over USB mux (USB unplugged / Trust dialog pending)".to_string());
                a.bounty_status_line = "iPhone Disconnected (USB Unplugged / Trust Dialog Pending)".to_string();
            }

            if !found_apps.is_empty() {
                a.jb_console.push(format!("[scan] enumerated {} on-device applications", found_apps.len()));
                if a.target_app.is_none() {
                    a.target_app = Some(found_apps[0].bundle_id.clone());
                }
                a.device_apps = found_apps;
            }
        }
    });
}

pub fn analyze_app_in_apex(bundle_id: &str) -> usize {
    let mut added_count = 0;
    if let Ok(mut a) = get_apex_state().lock() {
        a.target_app = Some(bundle_id.to_string());
        a.jb_console.push(format!("[bounty] initiating automated security audit on {bundle_id}..."));

        if let Some(app) = a.device_apps.iter().find(|it| it.bundle_id == bundle_id).cloned() {
            if app.allows_arbitrary_loads {
                a.findings.push(SecretFinding {
                    file: format!("{bundle_id}/Info.plist"),
                    line: 1,
                    rule: "ATS Cleartext Traffic Allowed (NSAllowsArbitraryLoads)".to_string(),
                    snippet: "<key>NSAppTransportSecurity</key><dict><key>NSAllowsArbitraryLoads</key><true/></dict>".to_string(),
                    severity: "High",
                });
                a.jb_console.push(format!("[vuln-high] {bundle_id}: NSAllowsArbitraryLoads=true (MitM cleartext risk)"));
                added_count += 1;
            }

            if !app.schemes.is_empty() {
                a.findings.push(SecretFinding {
                    file: format!("{bundle_id}/Info.plist"),
                    line: 1,
                    rule: "Exposed Custom URL Schemes (Deep Links)".to_string(),
                    snippet: format!("CFBundleURLSchemes: [{}]", app.schemes.join(", ")),
                    severity: "Medium",
                });
                a.jb_console.push(format!("[vuln-medium] {bundle_id}: {} registered custom schemes exposed", app.schemes.len()));
                added_count += 1;
            }

            if !app.path.is_empty() {
                a.jb_console.push(format!("[bounty] installed bundle path: {}", app.path));
            }

            a.jb_console.push(format!("[bounty] audit complete: {added_count} security findings forwarded to APEX Scanner"));
        }
    }
    added_count
}
