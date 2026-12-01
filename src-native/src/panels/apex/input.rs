//! Physical-iPhone input. Each action is offered to the backends in order
//! (WebDriverAgent, Frida HID bridge, CoreDevice HID, go-ios) until one takes it.

use super::*;
use crate::panels::hidden_cmd::hidden_cmd;
use reqwest::blocking::Client;
use std::time::Duration;

const WDA: &str = "http://127.0.0.1:8100";
const HID: &str = "http://127.0.0.1:8105";
/// Logical screen size in points; actions carry coordinates normalized to 0..1.
const PT_W: f64 = 414.0;
const PT_H: f64 = 896.0;

enum Action {
    Tap {
        nx: f64,
        ny: f64,
    },
    Swipe {
        from: (f64, f64),
        to: (f64, f64),
        duration: f64,
    },
    Keys {
        text: String,
        paste_first: bool,
    },
    Button(&'static str),
    Launch(String),
    Pasteboard(String),
}

trait InputBackend {
    /// True when this backend handled the action (later backends are skipped).
    fn send(&self, http: Option<&Client>, udid: &str, action: &Action) -> bool;
}

fn ok(r: reqwest::Result<reqwest::blocking::Response>) -> bool {
    r.map(|r| r.status().is_success()).unwrap_or(false)
}

struct Wda;
impl InputBackend for Wda {
    fn send(&self, http: Option<&Client>, _udid: &str, action: &Action) -> bool {
        let Some(c) = http else { return false };
        let post = |path: &str| c.post(format!("{WDA}/wda/{path}"));
        match action {
            Action::Tap { nx, ny } => ok(post("tap/0")
                .json(&serde_json::json!({"x": nx * PT_W, "y": ny * PT_H}))
                .send()),
            Action::Swipe { from, to, duration } => ok(post("dragfromtoforduration")
                .json(&serde_json::json!({
                    "fromX": from.0 * PT_W, "fromY": from.1 * PT_H,
                    "toX": to.0 * PT_W, "toY": to.1 * PT_H,
                    "duration": duration.max(0.1),
                }))
                .send()),
            Action::Keys { text, .. } => ok(post("keys")
                .json(&serde_json::json!({"value": [text]}))
                .send()),
            Action::Button("home") => ok(post("homescreen").send()),
            Action::Button("lock") => ok(post("lock").send()),
            Action::Button(b @ ("volumeUp" | "volumeDown")) => ok(post("pressButton")
                .json(&serde_json::json!({"name": b}))
                .send()),
            _ => false,
        }
    }
}

/// Frida native HID touch bridge on :8105.
struct FridaHid;
impl InputBackend for FridaHid {
    fn send(&self, http: Option<&Client>, _udid: &str, action: &Action) -> bool {
        let Some(c) = http else { return false };
        let url = match action {
            Action::Tap { nx, ny } => format!("{HID}/tap?x={nx:.4}&y={ny:.4}"),
            Action::Swipe { from, to, duration } => format!(
                "{HID}/swipe?from_x={:.4}&from_y={:.4}&to_x={:.4}&to_y={:.4}&duration={duration:.2}",
                from.0, from.1, to.0, to.1
            ),
            Action::Launch(bid) => format!("{HID}/launch?bid={bid}"),
            _ => return false,
        };
        ok(c.get(url).send())
    }
}

/// CoreDevice Indigo HID button via the pymobiledevice3 userspace tunnel.
struct PyHid;
impl InputBackend for PyHid {
    fn send(&self, _http: Option<&Client>, _udid: &str, action: &Action) -> bool {
        let Action::Button(button) = action else {
            return false;
        };
        let name = match *button {
            "volumeUp" => "volume-up",
            "volumeDown" => "volume-down",
            other => other,
        };
        let mut cmd = hidden_cmd(crate::panels::resolve_python_cmd());
        cmd.args([
            "-m",
            "pymobiledevice3",
            "developer",
            "core-device",
            "hid",
            "button",
            name,
            "--userspace",
        ]);
        cmd.output().map(|o| o.status.success()).unwrap_or(false)
    }
}

/// Last resort; always claims the action since nothing follows it.
struct GoIos;
impl GoIos {
    fn run(go_ios: &Path, udid: &str, args: &[String]) {
        let _ = hidden_cmd(go_ios)
            .args(args)
            .args(["--udid", udid, "--tunnel-info-port=60105"])
            .output();
    }
}
impl InputBackend for GoIos {
    fn send(&self, _http: Option<&Client>, udid: &str, action: &Action) -> bool {
        let Some(go_ios) = ::engine::domain::sentinel::jbops::go_ios_path() else {
            return true;
        };
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        match action {
            Action::Tap { nx, ny } => Self::run(
                &go_ios,
                udid,
                &s(&[
                    "ui",
                    "tap",
                    &format!("--x={:.0}", nx * PT_W),
                    &format!("--y={:.0}", ny * PT_H),
                ]),
            ),
            Action::Swipe { from, to, duration } => Self::run(
                &go_ios,
                udid,
                &s(&[
                    "ui",
                    "swipe",
                    &format!("--from-x={:.0}", from.0 * PT_W),
                    &format!("--from-y={:.0}", from.1 * PT_H),
                    &format!("--to-x={:.0}", to.0 * PT_W),
                    &format!("--to-y={:.0}", to.1 * PT_H),
                    &format!("--duration={:.2}", duration.max(0.15)),
                ]),
            ),
            Action::Keys { text, paste_first } => {
                if *paste_first {
                    Self::run(&go_ios, udid, &s(&["pasteboard", "set", text]));
                }
                Self::run(
                    &go_ios,
                    udid,
                    &s(&["ui", "type", &format!("--text={text}")]),
                );
            }
            Action::Button(b) => Self::run(&go_ios, udid, &s(&["ui", "button", b])),
            Action::Launch(bid) => Self::run(&go_ios, udid, &s(&["launch", bid])),
            Action::Pasteboard(text) => Self::run(&go_ios, udid, &s(&["pasteboard", "set", text])),
        }
        true
    }
}

const BACKENDS: [&dyn InputBackend; 4] = [&Wda, &FridaHid, &PyHid, &GoIos];

/// Runs `action` on a worker thread: `log` first, then the backend chain, then
/// `settle_ms` and (when `refresh`) a screenshot so the panel shows the result.
fn spawn_input(
    udid: String,
    http_timeout_ms: u64,
    action: Action,
    settle_ms: u64,
    refresh: bool,
    log: impl FnOnce(&mut ApexState) + Send + 'static,
) {
    std::thread::spawn(move || {
        if let Ok(mut a) = get_apex_state().lock() {
            log(&mut a);
        }
        let http = Client::builder()
            .timeout(Duration::from_millis(http_timeout_ms))
            .build()
            .ok();
        for backend in BACKENDS {
            if backend.send(http.as_ref(), &udid, &action) {
                break;
            }
        }
        if settle_ms > 0 {
            std::thread::sleep(Duration::from_millis(settle_ms));
        }
        if refresh {
            capture_device_screenshot_background(udid);
        }
    });
}

/// Pixel coordinates (828x1792) or already-normalized values to 0..1.
fn norm(v: f64, px: f64) -> f64 {
    if v > 1.0 {
        (v / px).clamp(0.0, 1.0)
    } else {
        v.clamp(0.0, 1.0)
    }
}

pub fn send_device_tap_background(udid: String, x: f64, y: f64) {
    if udid.trim().is_empty() {
        return;
    }
    let (nx, ny) = (norm(x, 828.0), norm(y, 1792.0));
    spawn_input(udid, 150, Action::Tap { nx, ny }, 50, false, move |a| {
        a.last_touch_coords = Some((x, y));
        a.jb_console.push(format!(
            "[touch] tap at ({x:.1}, {y:.1}) [norm: {nx:.3}, {ny:.3}]"
        ));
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
    let from = (norm(from_x, 828.0), norm(from_y, 1792.0));
    let to = (norm(to_x, 828.0), norm(to_y, 1792.0));
    spawn_input(
        udid,
        200,
        Action::Swipe { from, to, duration },
        0,
        false,
        move |a| {
            a.jb_console.push(format!(
                "[touch] swipe ({from_x:.0},{from_y:.0}) -> ({to_x:.0},{to_y:.0}) [{duration:.2}s]"
            ));
        },
    );
}

pub fn send_device_scroll_background(udid: String, scroll_y: f32) {
    // Scrolling content down means the finger swipes up, and vice versa.
    let (from_y, to_y) = if scroll_y > 0.0 {
        (1250.0, 550.0)
    } else {
        (550.0, 1250.0)
    };
    send_device_swipe_background(udid, 414.0, from_y, 414.0, to_y, 0.22);
}

pub fn send_device_hardware_button_background(udid: String, button: &'static str) {
    if udid.trim().is_empty() {
        return;
    }
    spawn_input(udid, 200, Action::Button(button), 50, true, move |a| {
        a.jb_console.push(format!(
            "[hw] hardware button '{button}' triggered on iOS device"
        ));
        if button == "home" {
            a.active_foreground_app = None;
            a.jb_console
                .push("[springboard] returned to SpringBoard home screen".to_string());
        }
    });
}

pub fn send_device_text_background(udid: String, text: String) {
    if udid.trim().is_empty() || text.is_empty() {
        return;
    }
    let logged = text.clone();
    let action = Action::Keys {
        text,
        paste_first: true,
    };
    spawn_input(udid, 200, action, 40, true, move |a| {
        a.jb_console
            .push(format!("[type] typing '{logged}' on iOS physical device"));
    });
}

pub fn send_device_key_background(udid: String, key: String) {
    if udid.trim().is_empty() {
        return;
    }
    let text = match key.as_str() {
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
    let action = Action::Keys {
        text: text.to_string(),
        paste_first: false,
    };
    spawn_input(udid, 800, action, 50, true, |_| {});
}

pub fn paste_clipboard_to_device_background(udid: String, text: String) {
    if udid.trim().is_empty() || text.is_empty() {
        return;
    }
    let len = text.len();
    spawn_input(udid, 200, Action::Pasteboard(text), 0, false, move |a| {
        a.jb_console.push(format!(
            "[clipboard] synced {len} bytes to iPhone pasteboard"
        ));
    });
}

pub fn launch_app_on_device_background(udid: String, bundle_id: String) {
    let bid = bundle_id.clone();
    spawn_input(udid, 800, Action::Launch(bundle_id), 600, true, move |a| {
        a.active_foreground_app = Some(bid.clone());
        a.target_app = Some(bid.clone());
        a.jb_console
            .push(format!("[launch] spawning {bid} on iOS device"));
    });
}
