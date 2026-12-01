use super::*;

pub fn clear_jb_console() {
    if let Ok(mut a) = get_apex_state().lock() {
        a.jb_console.clear();
    }
}

pub fn type_text_device_background(udid: String, text: String) {
    if udid.trim().is_empty() {
        return;
    }
    let t_clone = text.clone();
    let u_clone = udid.clone();
    std::thread::spawn(move || {
        if let Ok(mut a) = get_apex_state().lock() {
            a.jb_console.push(format!("[input] typing '{}' into iOS device ({udid})...", t_clone));
        }
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_millis(1500))
            .build();
        if let Ok(c) = client {
            let _ = c.post("http://127.0.0.1:8100/wda/keys").json(&serde_json::json!({
                "value": [t_clone]
            })).send();
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
        capture_device_screenshot_background(u_clone);
    });
}

pub fn send_device_tap_background(udid: String, x: f64, y: f64) {
    if udid.trim().is_empty() {
        return;
    }
    std::thread::spawn(move || {
        let norm_x = if x > 1.0 { (x / 828.0).clamp(0.0, 1.0) } else { x.clamp(0.0, 1.0) };
        let norm_y = if y > 1.0 { (y / 1792.0).clamp(0.0, 1.0) } else { y.clamp(0.0, 1.0) };
        let pt_x = norm_x * 414.0;
        let pt_y = norm_y * 896.0;

        if let Ok(mut a) = get_apex_state().lock() {
            a.last_touch_coords = Some((x, y));
            a.jb_console.push(format!("[touch] tap at ({:.1}, {:.1}) [norm: {:.3}, {:.3}]", x, y, norm_x, norm_y));
        }

        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_millis(150))
            .build();
        let mut handled = false;
        if let Ok(ref c) = client {
            // First attempt: WebDriverAgent (port 8100)
            let tap_payload = serde_json::json!({
                "x": pt_x,
                "y": pt_y
            });
            if let Ok(resp) = c.post("http://127.0.0.1:8100/wda/tap/0").json(&tap_payload).send() {
                if resp.status().is_success() {
                    handled = true;
                }
            }
            // Second attempt: Frida Native HID Touch Bridge (port 8105)
            if !handled {
                let url = format!("http://127.0.0.1:8105/tap?x={:.4}&y={:.4}", norm_x, norm_y);
                if let Ok(resp) = c.get(&url).send() {
                    if resp.status().is_success() {
                        handled = true;
                    }
                }
            }
        }
        if !handled {
            if let Some(go_ios) = ::engine::domain::sentinel::jbops::go_ios_path() {
                let mut cmd = std::process::Command::new(go_ios);
                cmd.args([
                    "ui", "tap",
                    &format!("--x={:.0}", pt_x),
                    &format!("--y={:.0}", pt_y),
                    "--udid", &udid,
                    "--tunnel-info-port=60105"
                ]);
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    cmd.creation_flags(0x08000000);
                }
                let _ = cmd.output();
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    });
}

pub fn send_device_swipe_background(
    udid: String,
    from_x: f64,
    from_y: f64,
    to_x: f64,
    to_y: f64,
    duration: f64,
) {
    if udid.trim().is_empty() {
        return;
    }
    let u_clone = udid.clone();
    std::thread::spawn(move || {
        let from_nx = if from_x > 1.0 { (from_x / 828.0).clamp(0.0, 1.0) } else { from_x.clamp(0.0, 1.0) };
        let from_ny = if from_y > 1.0 { (from_y / 1792.0).clamp(0.0, 1.0) } else { from_y.clamp(0.0, 1.0) };
        let to_nx = if to_x > 1.0 { (to_x / 828.0).clamp(0.0, 1.0) } else { to_x.clamp(0.0, 1.0) };
        let to_ny = if to_y > 1.0 { (to_y / 1792.0).clamp(0.0, 1.0) } else { to_y.clamp(0.0, 1.0) };

        if let Ok(mut a) = get_apex_state().lock() {
            a.jb_console.push(format!(
                "[touch] swipe ({:.0},{:.0}) -> ({:.0},{:.0}) [{:.2}s]",
                from_x, from_y, to_x, to_y, duration
            ));
        }
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_millis(200))
            .build();
        let mut handled = false;
        if let Ok(ref c) = client {
            // First attempt: WDA
            let payload = serde_json::json!({
                "fromX": from_nx * 414.0,
                "fromY": from_ny * 896.0,
                "toX": to_nx * 414.0,
                "toY": to_ny * 896.0,
                "duration": duration.max(0.1)
            });
            if let Ok(resp) = c.post("http://127.0.0.1:8100/wda/dragfromtoforduration").json(&payload).send() {
                if resp.status().is_success() {
                    handled = true;
                }
            }
            // Second attempt: Frida Native HID Touch Bridge
            if !handled {
                let url = format!(
                    "http://127.0.0.1:8105/swipe?from_x={:.4}&from_y={:.4}&to_x={:.4}&to_y={:.4}&duration={:.2}",
                    from_nx, from_ny, to_nx, to_ny, duration
                );
                if let Ok(resp) = c.get(&url).send() {
                    if resp.status().is_success() {
                        handled = true;
                    }
                }
            }
        }
        if !handled {
            if let Some(go_ios) = ::engine::domain::sentinel::jbops::go_ios_path() {
                let mut cmd = std::process::Command::new(go_ios);
                cmd.args([
                    "ui", "swipe",
                    &format!("--from-x={:.0}", from_nx * 414.0),
                    &format!("--from-y={:.0}", from_ny * 896.0),
                    &format!("--to-x={:.0}", to_nx * 414.0),
                    &format!("--to-y={:.0}", to_ny * 896.0),
                    &format!("--duration={:.2}", duration.max(0.15)),
                    "--udid", &u_clone,
                    "--tunnel-info-port=60105"
                ]);
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    cmd.creation_flags(0x08000000);
                }
                let _ = cmd.output();
            }
        }
    });
}

pub fn send_device_scroll_background(udid: String, scroll_y: f32) {
    if udid.trim().is_empty() {
        return;
    }
    let (from_y, to_y) = if scroll_y > 0.0 {
        // Scroll down content: finger swipes upwards
        (1250.0, 550.0)
    } else {
        // Scroll up content: finger swipes downwards
        (550.0, 1250.0)
    };
    send_device_swipe_background(udid, 414.0, from_y, 414.0, to_y, 0.22);
}

pub fn send_device_hardware_button_background(udid: String, button: &'static str) {
    if udid.trim().is_empty() {
        return;
    }
    let u_clone = udid.clone();
    std::thread::spawn(move || {
        if let Ok(mut a) = get_apex_state().lock() {
            a.jb_console.push(format!("[hw] hardware button '{button}' triggered on iOS device"));
            if button == "home" {
                a.active_foreground_app = None;
                a.jb_console.push("[springboard] returned to SpringBoard home screen".to_string());
            }
        }
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_millis(200))
            .build();
        let mut handled = false;
        if let Ok(ref c) = client {
            // First attempt: WebDriverAgent (port 8100)
            if button == "home" {
                if let Ok(resp) = c.post("http://127.0.0.1:8100/wda/homescreen").send() {
                    if resp.status().is_success() { handled = true; }
                }
            } else if button == "lock" {
                if let Ok(resp) = c.post("http://127.0.0.1:8100/wda/lock").send() {
                    if resp.status().is_success() { handled = true; }
                }
            } else if button == "volumeUp" || button == "volumeDown" {
                if let Ok(resp) = c.post("http://127.0.0.1:8100/wda/pressButton").json(&serde_json::json!({
                    "name": button
                })).send() {
                    if resp.status().is_success() { handled = true; }
                }
            }
        }
        // Second attempt: CoreDevice Indigo HID button via python userspace tunnel
        if !handled {
            let hid_name = match button {
                "home" => "home",
                "lock" => "lock",
                "volumeUp" => "volume-up",
                "volumeDown" => "volume-down",
                other => other,
            };
            let py = crate::panels::resolve_python_cmd();
            let mut py_cmd = std::process::Command::new(py);
            py_cmd.args(["-m", "pymobiledevice3", "developer", "core-device", "hid", "button", hid_name, "--userspace"]);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                py_cmd.creation_flags(0x08000000);
            }
            if let Ok(out) = py_cmd.output() {
                if out.status.success() {
                    handled = true;
                }
            }
        }
        // Third attempt: go-ios ui button
        if !handled {
            if let Some(go_ios) = ::engine::domain::sentinel::jbops::go_ios_path() {
                let mut cmd = std::process::Command::new(go_ios);
                cmd.args(["ui", "button", button, "--udid", &udid, "--tunnel-info-port=60105"]);
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    cmd.creation_flags(0x08000000);
                }
                let _ = cmd.output();
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        capture_device_screenshot_background(u_clone);
    });
}

pub fn send_device_text_background(udid: String, text: String) {
    if udid.trim().is_empty() || text.is_empty() {
        return;
    }
    let u_clone = udid.clone();
    let text_clone = text.clone();
    std::thread::spawn(move || {
        if let Ok(mut a) = get_apex_state().lock() {
            a.jb_console.push(format!("[type] typing '{}' on iOS physical device", text_clone));
        }
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_millis(200))
            .build();
        let mut handled = false;
        if let Ok(ref c) = client {
            // 1. WDA keys API
            let payload = serde_json::json!({
                "value": [text_clone]
            });
            if let Ok(resp) = c.post("http://127.0.0.1:8100/wda/keys").json(&payload).send() {
                if resp.status().is_success() {
                    handled = true;
                }
            }
        }
        if !handled {
            if let Some(go_ios) = ::engine::domain::sentinel::jbops::go_ios_path() {
                // First sync pasteboard so user can immediately paste if needed
                let mut pb_cmd = std::process::Command::new(&go_ios);
                pb_cmd.args([
                    "pasteboard", "set",
                    &text_clone,
                    "--udid", &u_clone,
                    "--tunnel-info-port=60105",
                ]);
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    pb_cmd.creation_flags(0x08000000);
                }
                let _ = pb_cmd.output();

                // Direct UI typing
                let mut cmd = std::process::Command::new(go_ios);
                cmd.args([
                    "ui", "type",
                    &format!("--text={}", text_clone),
                    "--udid", &u_clone,
                    "--tunnel-info-port=60105",
                ]);
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    cmd.creation_flags(0x08000000);
                }
                let _ = cmd.output();
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(40));
        capture_device_screenshot_background(u_clone);
    });
}

pub fn paste_clipboard_to_device_background(udid: String, text: String) {
    if udid.trim().is_empty() || text.is_empty() {
        return;
    }
    let u_clone = udid.clone();
    let text_clone = text.clone();
    std::thread::spawn(move || {
        if let Ok(mut a) = get_apex_state().lock() {
            a.jb_console.push(format!("[clipboard] synced {} bytes to iPhone pasteboard", text_clone.len()));
        }
        if let Some(go_ios) = ::engine::domain::sentinel::jbops::go_ios_path() {
            let mut cmd = std::process::Command::new(go_ios);
            cmd.args([
                "pasteboard", "set",
                &text_clone,
                "--udid", &u_clone,
                "--tunnel-info-port=60105",
            ]);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x08000000);
            }
            let _ = cmd.output();
        }
    });
}

pub fn send_device_key_background(udid: String, key: String) {
    if udid.trim().is_empty() {
        return;
    }
    let u_clone = udid.clone();
    std::thread::spawn(move || {
        let key_str = match key.as_str() {
            "Backspace" | "backspace" => "\u{e003}",
            "Enter" | "enter" => "\n",
            "Tab" | "tab" => "\t",
            "Delete" | "delete" => "\u{e017}",
            "ArrowLeft" | "left" => "\u{e012}",
            "ArrowUp" | "up" => "\u{e013}",
            "ArrowRight" | "right" => "\u{e014}",
            "ArrowDown" | "down" => "\u{e015}",
            other => other,
        };
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_millis(800))
            .build();
        let mut handled = false;
        if let Ok(ref c) = client {
            let payload = serde_json::json!({
                "value": [key_str]
            });
            if let Ok(resp) = c.post("http://127.0.0.1:8100/wda/keys").json(&payload).send() {
                if resp.status().is_success() {
                    handled = true;
                }
            }
        }
        if !handled {
            if let Some(go_ios) = ::engine::domain::sentinel::jbops::go_ios_path() {
                let mut cmd = std::process::Command::new(go_ios);
                cmd.args([
                    "ui", "type",
                    &format!("--text={}", key_str),
                    "--udid", &udid,
                    "--tunnel-info-port=60105",
                ]);
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    cmd.creation_flags(0x08000000);
                }
                let _ = cmd.output();
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        capture_device_screenshot_background(u_clone);
    });
}

pub fn launch_app_on_device_background(udid: String, bundle_id: String) {
    let bid_clone = bundle_id.clone();
    let u_clone = udid.clone();
    std::thread::spawn(move || {
        if let Ok(mut a) = get_apex_state().lock() {
            a.active_foreground_app = Some(bundle_id.clone());
            a.target_app = Some(bundle_id.clone());
            a.jb_console.push(format!("[launch] spawning {bundle_id} on iOS device"));
        }
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_millis(800))
            .build();
        let mut launched = false;
        if let Ok(ref c) = client {
            let url = format!("http://127.0.0.1:8105/launch?bid={bid_clone}");
            if let Ok(resp) = c.get(&url).send() {
                if resp.status().is_success() {
                    launched = true;
                }
            }
        }
        if !launched {
            if let Some(go_ios) = ::engine::domain::sentinel::jbops::go_ios_path() {
                let mut cmd = std::process::Command::new(go_ios);
                cmd.args(["launch", &bid_clone, "--udid", &udid, "--tunnel-info-port=60105"]);
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    cmd.creation_flags(0x08000000);
                }
                let _ = cmd.output();
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(600));
        capture_device_screenshot_background(u_clone);
    });
}

#[allow(dead_code)]
pub fn launch_target_app_background(udid: String, bundle_id: String) {
    launch_app_on_device_background(udid, bundle_id);
}

