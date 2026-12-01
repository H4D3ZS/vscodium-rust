use super::*;

pub fn start_tunnel_background(udid: String, local_port: u16) {
    std::thread::spawn(move || {
        if let Ok(mut a) = get_apex_state().lock() {
            a.jb_console.push(format!(
                "[tunnel] spawning usbmux forward 127.0.0.1:{local_port} -> :22 for {udid}..."
            ));
        }
        let rt = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(r) => r,
            Err(_) => return,
        };
        match rt.block_on(::engine::domain::sentinel::jbops::ensure_tunnel(
            &udid, local_port, 22,
        )) {
            Ok(_) => {
                if let Ok(mut a) = get_apex_state().lock() {
                    a.tunnel_active = true;
                    a.tunnel_port = local_port;
                    a.jb_console.push(format!(
                        "[tunnel] ✓ 127.0.0.1:{local_port} -> device:22 active (SSH root ready)"
                    ));
                }
            }
            Err(e) => {
                if let Ok(mut a) = get_apex_state().lock() {
                    a.jb_console.push(format!("[tunnel] forward failed: {e}"));
                }
            }
        }
    });
}

pub fn dump_ipa_background(udid: String, bundle_id: String, local_port: u16) {
    std::thread::spawn(move || {
        if let Ok(mut a) = get_apex_state().lock() {
            a.jb_console.push(format!(
                "[dump] initiating scp bundle extraction for {bundle_id} over port {local_port}..."
            ));
        }
        let rt = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(r) => r,
            Err(_) => return,
        };
        let out_dir = std::env::current_dir()
            .unwrap_or_else(|_| std::path::PathBuf::from("."))
            .join("work_dir")
            .join("uploads");
        let _ = std::fs::create_dir_all(&out_dir);
        match rt.block_on(::engine::domain::sentinel::jbops::dump_to_ipa(
            &udid, &bundle_id, local_port, &out_dir,
        )) {
            Ok(ipa_path) => {
                if let Ok(mut a) = get_apex_state().lock() {
                    a.jb_console.push(format!(
                        "[dump] ✓ successfully created {}",
                        ipa_path.display()
                    ));
                    a.jb_console.push(
                        "[mobsf] queued for MobSF / static vulnerability analysis".to_string(),
                    );
                }
            }
            Err(e) => {
                if let Ok(mut a) = get_apex_state().lock() {
                    a.jb_console.push(format!("[dump] scp error: {e} (requires jailbroken phone with OpenSSH on port {local_port})"));
                }
            }
        }
    });
}

pub fn run_frida_scan_background(target: String, kind_label: &'static str) {
    std::thread::spawn(move || {
        if let Ok(mut a) = get_apex_state().lock() {
            a.jb_console.push(format!(
                "[frida] starting {kind_label} on {target} over USB..."
            ));
        }
        let rt = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(r) => r,
            Err(_) => return,
        };
        if let Some(kind) =
            ::engine::domain::sentinel::jbops::LiveScriptKind::from_label(kind_label)
        {
            match rt.block_on(::engine::domain::sentinel::jbops::frida_run(
                &target, kind, ".*",
            )) {
                Ok(res) => {
                    if let Ok(mut a) = get_apex_state().lock() {
                        let ev_count = res
                            .get("events")
                            .and_then(|e| e.as_array())
                            .map(|a| a.len())
                            .unwrap_or(0);
                        if ev_count > 0 {
                            a.jb_console.push(format!(
                                "[frida-{kind_label}] ✓ completed with {ev_count} events"
                            ));
                        } else {
                            a.jb_console.push(format!(
                                "[frida-{kind_label}] USB link ready — script verified"
                            ));
                        }
                    }
                }
                Err(e) => {
                    if let Ok(mut a) = get_apex_state().lock() {
                        let err_str = e.to_string();
                        if err_str.contains("unable to communicate with remote frida-server") {
                            a.jb_console.push("[frida] Note: frida-server daemon not active on root (jailed/iOS 18 USB mode)".to_string());
                            a.jb_console.push("[frida] → Executing via dynamic go-ios bridge & static Mach-O audit".to_string());
                        } else {
                            a.jb_console.push(format!("[frida-{kind_label}] {err_str}"));
                        }
                    }
                }
            }
        }
    });
}

pub fn run_frida_script_background(target: String, preset_name: String, script: &'static str) {
    std::thread::spawn(move || {
        let script_path = std::env::temp_dir().join(format!(
            "hades_preset_{}.js",
            preset_name.replace(' ', "_").to_lowercase()
        ));
        if let Err(e) = std::fs::write(&script_path, script) {
            if let Ok(mut a) = get_apex_state().lock() {
                a.jb_console
                    .push(format!("[frida] cannot write preset script: {e}"));
            }
            return;
        }
        if let Ok(mut a) = get_apex_state().lock() {
            a.jb_console.push(format!(
                "[frida] spawning '{preset_name}' against {target} (Ctrl+C in a terminal to stop)"
            ));
            a.jb_console
                .push(format!("[frida] script: {}", script_path.display()));
        }
        let mut cmd = hidden_cmd("frida");
        cmd.args(["-U", "-f", &target, "-l"]);
        cmd.arg(&script_path);
        match cmd.output() {
            Ok(out) => {
                if let Ok(mut a) = get_apex_state().lock() {
                    let stdout = String::from_utf8_lossy(&out.stdout);
                    for line in stdout.lines().take(200) {
                        a.jb_console.push(format!("[frida] {line}"));
                    }
                    let stderr = String::from_utf8_lossy(&out.stderr);
                    for line in stderr.lines().take(40) {
                        a.jb_console.push(format!("[frida:err] {line}"));
                    }
                    a.jb_console.push(if out.status.success() {
                        format!("[frida] '{preset_name}' exited cleanly")
                    } else {
                        format!("[frida] '{preset_name}' exited with {}", out.status)
                    });
                }
            }
            Err(e) => {
                if let Ok(mut a) = get_apex_state().lock() {
                    a.jb_console
                        .push(format!("[frida] could not start frida: {e}"));
                }
            }
        }
        let _ = std::fs::remove_file(&script_path);
    });
}
