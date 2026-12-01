use super::*;
use ::engine::domain::sentinel::jbops;
use serde_json::Value;

fn str_field(row: &Value, keys: &[&str], default: &str) -> String {
    keys.iter()
        .find_map(|k| row.get(k).and_then(Value::as_str))
        .unwrap_or(default)
        .to_string()
}

impl IPhoneDeviceInfo {
    fn from_row(r: &Value) -> Option<Self> {
        let udid = str_field(r, &["udid"], "");
        if udid.is_empty() {
            return None;
        }
        Some(Self {
            udid,
            name: str_field(r, &["devicename", "name"], "iPhone"),
            model: str_field(r, &["model"], "iOS Device"),
            ios_version: str_field(r, &["ios_version"], ""),
            connection: format!("{} (usbmuxd)", str_field(r, &["connection"], "USB")),
        })
    }
}

impl IPhoneAppInfo {
    fn from_row(a: &Value) -> Option<Self> {
        let bundle_id = str_field(a, &["bundle"], "");
        if bundle_id.is_empty() {
            return None;
        }
        Some(Self {
            display_name: str_field(a, &["name"], &bundle_id),
            version: str_field(a, &["version"], ""),
            app_type: str_field(a, &["type"], "User"),
            path: str_field(a, &["path"], ""),
            schemes: a
                .get("schemes")
                .and_then(Value::as_array)
                .map(|s| {
                    s.iter()
                        .filter_map(|v| v.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default(),
            allows_arbitrary_loads: a
                .get("allows_arbitrary_loads")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            bundle_id,
        })
    }
}

/// Everything one refresh probe learned, applied to `ApexState` in a single lock.
struct Probe {
    devices: Vec<IPhoneDeviceInfo>,
    apps: Vec<IPhoneAppInfo>,
    tunnel_reachable: bool,
    frida: Option<String>,
    go_ios: Option<std::path::PathBuf>,
}

fn probe(rt: &tokio::runtime::Runtime) -> Probe {
    let devices = match rt.block_on(jbops::list_devices()) {
        Ok(rows) => rows.iter().filter_map(IPhoneDeviceInfo::from_row).collect(),
        Err(e) => {
            log(format!("[scan] device listing notice: {e}"));
            Vec::new()
        }
    };
    let first_udid = devices.first().map(|d: &IPhoneDeviceInfo| d.udid.clone());
    let apps = rt
        .block_on(jbops::list_apps(first_udid.as_deref()))
        .map(|rows| rows.iter().filter_map(IPhoneAppInfo::from_row).collect())
        .unwrap_or_default();
    Probe {
        devices,
        apps,
        tunnel_reachable: rt.block_on(jbops::is_port_reachable(2222)),
        frida: jbops::frida_bin(),
        go_ios: jbops::go_ios_path(),
    }
}

impl ApexState {
    fn apply_probe(&mut self, p: Probe) {
        self.is_scanning_devices = false;
        self.tunnel_port_reachable = p.tunnel_reachable;
        self.frida_available = p.frida.is_some();
        self.go_ios_available = p.go_ios.is_some();
        self.jb_console.push(match &p.go_ios {
            Some(gp) => format!("[toolchain] ✓ go-ios toolchain ready: {}", gp.display()),
            None => "[toolchain] [!] go-ios binary missing (place ios.exe in workspace root)"
                .to_string(),
        });
        self.jb_console.push(match &p.frida {
            Some(fp) => format!("[toolchain] ✓ Frida CLI ready: {fp}"),
            None => {
                "[toolchain] [!] Frida Tools Missing (Run: pip install frida-tools)".to_string()
            }
        });
        let t_port = self.tunnel_port;
        self.jb_console.push(if p.tunnel_reachable {
            format!("[tunnel] ✓ SSH tunnel reachable on 127.0.0.1:{t_port}")
        } else {
            format!("[tunnel] [-] SSH tunnel port {t_port} closed (OpenSSH unreachable — click 'Tunnel' after connecting device)")
        });
        self.apply_devices(p.devices);
        if !p.apps.is_empty() {
            self.jb_console.push(format!(
                "[scan] enumerated {} on-device applications",
                p.apps.len()
            ));
            if self.target_app.is_none() {
                self.target_app = Some(p.apps[0].bundle_id.clone());
            }
            self.device_apps = p.apps;
        }
    }

    fn apply_devices(&mut self, devices: Vec<IPhoneDeviceInfo>) {
        if devices.is_empty() {
            self.connected_devices.clear();
            self.selected_udid = None;
            self.device_apps.clear();
            self.jb_console.push("[scan] [-] No iOS devices detected over USB mux (USB unplugged / Trust dialog pending)".to_string());
            self.bounty_status_line =
                "iPhone Disconnected (USB Unplugged / Trust Dialog Pending)".to_string();
            return;
        }
        self.jb_console
            .push(format!("[scan] detected {} iOS device(s)", devices.len()));
        for d in &devices {
            self.jb_console
                .push(format!("[device] {} — {} ({})", d.name, d.model, d.udid));
        }
        if self.selected_udid.is_none() {
            self.selected_udid = Some(devices[0].udid.clone());
        }
        self.bounty_status_line = format!("Device online: {}", devices[0].name);
        self.connected_devices = devices;
    }
}

pub fn trigger_device_refresh() {
    std::thread::spawn(move || {
        if let Ok(mut a) = get_apex_state().lock() {
            a.is_scanning_devices = true;
            a.jb_console
                .push("[scan] probing USB mux and go-ios for connected devices...".to_string());
        }
        let rt = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(r) => r,
            Err(e) => {
                if let Ok(mut a) = get_apex_state().lock() {
                    a.is_scanning_devices = false;
                    a.jb_console
                        .push(format!("[scan] error creating runtime: {e}"));
                }
                return;
            }
        };
        let p = probe(&rt);
        if let Ok(mut a) = get_apex_state().lock() {
            a.apply_probe(p);
        }
    });
}

pub fn analyze_app_in_apex(bundle_id: &str) -> usize {
    let mut added_count = 0;
    if let Ok(mut a) = get_apex_state().lock() {
        a.target_app = Some(bundle_id.to_string());
        a.jb_console.push(format!(
            "[bounty] initiating automated security audit on {bundle_id}..."
        ));

        if let Some(app) = a
            .device_apps
            .iter()
            .find(|it| it.bundle_id == bundle_id)
            .cloned()
        {
            if app.allows_arbitrary_loads {
                a.findings.push(SecretFinding {
                    file: format!("{bundle_id}/Info.plist"),
                    line: 1,
                    rule: "ATS Cleartext Traffic Allowed (NSAllowsArbitraryLoads)".to_string(),
                    snippet: "<key>NSAppTransportSecurity</key><dict><key>NSAllowsArbitraryLoads</key><true/></dict>".to_string(),
                    severity: "High",
                });
                a.jb_console.push(format!(
                    "[vuln-high] {bundle_id}: NSAllowsArbitraryLoads=true (MitM cleartext risk)"
                ));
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
                a.jb_console.push(format!(
                    "[vuln-medium] {bundle_id}: {} registered custom schemes exposed",
                    app.schemes.len()
                ));
                added_count += 1;
            }

            if !app.path.is_empty() {
                a.jb_console
                    .push(format!("[bounty] installed bundle path: {}", app.path));
            }

            a.jb_console.push(format!("[bounty] audit complete: {added_count} security findings forwarded to APEX Scanner"));
        }
    }
    added_count
}
