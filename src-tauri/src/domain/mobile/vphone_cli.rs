//! vphone-cli — real iOS guests through Apple's Virtualization.framework.
//!
//! Not to be confused with `mobile_toolchain`'s "vPhone", which is the
//! Virtual-iPhone-Emulator (acheron / rax) project. This module drives
//! Lakr233's `vphone-cli`, which ships as `VPhone.bundle` and boots a real iOS
//! kernel in a VM.
//!
//! Ported from upstream's Electron host service (`packages/desktop/src/host/
//! vphoneService.ts`). Everything here talks to `vphone-cli` (which ships as
//! `VPhone.bundle`) and to the guest's `vphoned` HTTP API.
//!
//! Two differences from the Electron original, both forced by the host:
//!   * The bearer token never leaves this process. The frontend addresses a
//!     guest by VM name and this module looks the handshake up, instead of
//!     handing `(url, token)` to the webview as the Electron pane did.
//!   * There is no window-capture fast path (Electron's `desktopCapturer` +
//!     `getUserMedia`, measured 55fps). Frames come from the guest's own
//!     `screen.screenshot` at 20-28fps, which is why `headless` defaults to
//!     true here — the VM window would be pure overhead.
//!
//! No `tauri::` imports: this is engine code the native gpui shell links
//! against (`--no-default-features`). State is pollable rather than pushed —
//! every frame is parked in a slot (`latest_frame`) the panel reads, decodes
//! and blits itself. The guest hands us base64 JPEG; the slot holds the
//! decoded bytes.

use std::collections::HashMap;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use rand::Rng;
use serde::Serialize;
use serde_json::{json, Value};

use crate::event_sink::spawn_detached;

// Host headroom. macOS plus the IDE need their own RAM, and a
// Virtualization.framework guest gets a fixed allocation with no ballooning —
// whatever the guest takes is gone from the host for the VM's whole life.
//
// HOST_RESERVE_MB is the comfortable reserve. HOST_MIN_RESERVE_MB is the floor
// an informed user may dip into with allow_overcommit, below which macOS itself
// cannot function.
const HOST_RESERVE_MB: u64 = 4096;
const HOST_MIN_RESERVE_MB: u64 = 2048;
const MIN_GUEST_MB: u64 = 1024;
// vphone's own default is 8192, which only fits hosts with >= 16GB.
const MAX_GUEST_MB: u64 = 8192;

// A cold guest boot is minutes, not seconds, on consumer hardware.
const API_WAIT_SECS: u64 = 10 * 60;
const API_POLL_MS: u64 = 2_000;

const DEFAULT_DISK_GB: u64 = 20;
const MIN_DISK_GB: u64 = 16;
const MAX_DISK_GB: u64 = 256;

/// `cfw install` refuses to run with less than this free, whatever the VM's own
/// disk size is — a 20GB VM still needs it. The restore tree accounts for the
/// rest, so the practical floor to start is CFW_FREE_GB + RESTORE_TREE_GB.
const CFW_FREE_GB: u64 = 50;
const RESTORE_TREE_GB: u64 = 22;

/// vphone ships as VPhone.bundle, not a loose binary. The bundle must stay
/// intact and be launched in place: vphone-cli finds its companion vphone-vm
/// (which carries the virtualization entitlements) by resolving its own
/// executable path, so a symlink into bin/ breaks the VM launch.
const BUNDLE_SUFFIX: &str = "VPhone.bundle/Contents/MacOS/vphone-cli";

/// Lean profile. Rather than fight for a bigger fixed allocation on a small
/// host, cut what the guest and host spend so a smaller one goes further.
///
/// `--service-profile trimmed`, `--remove-apps` and `--trim standard` are
/// already vphone's defaults; they are repeated so the profile is one explicit
/// list rather than a mix of defaults and overrides.
const LEAN_CREATE_FLAGS: &[&str] = &[
    "--slim", "on",
    "--trim", "standard",
    "--keep-languages", "en",
    "--service-profile", "trimmed", // ~140 launchd jobs off
    "--remove-apps", "on",          // App Store, TV, News, Messages, Wallet, …
    "--accounts-off",               // akd, amsaccountsd, appleaccountd
];

/// Delay applied after each frame completes, not a fixed interval. Measured on
/// the upstream guest: the transport floor is 1.7ms but `screen.screenshot`
/// itself costs 23-97ms, a fixed-cost full-resolution encode that ignores any
/// scale/quality param. Every capture returns a distinct frame, so the guest is
/// not the limiter and 0 simply takes frames as fast as vphoned hands them over.
const CAPTURE_FAST_MS: u64 = 0;

/// Pacing for a guest attached over the network: ~15fps, which a home WiFi
/// link carries comfortably at this frame size.
// Was 66ms, a defensive guess against WiFi saturation. The guest's sustained
// screenshot rate is only ~6-8fps (full-res JPEG on 3 guest CPUs), well under
// what the LAN carries, so the pacing just lowered an already source-bound rate.
// 0 lets capture run at the guest's own ceiling; still per-guest adjustable for
// a genuinely weak link.
pub const REMOTE_PACING_MS: u64 = 0;

/// One profile per host class, auto-selected, so a machine offers a single
/// answer rather than a menu. The sliders in the panel still allow anything
/// within the host's ceiling.
///
/// Sized from measurement on an 8GB M1 rather than estimate:
///   3072MB / 4 CPU -> 3150MB host footprint, 280 guest processes
///   2048MB / 3 CPU -> 2124MB host footprint, 241 guest processes, 7s boot
#[derive(Serialize, Clone)]
pub struct VphoneProfile {
    pub id: &'static str,
    pub label: &'static str,
    pub ram_mb: u64,
    pub disk_gb: u64,
    pub cpu: u64,
    pub min_host_gb: u64,
    pub note: &'static str,
}

const PROFILES: &[VphoneProfile] = &[
    VphoneProfile {
        id: "standard",
        label: "Standard",
        ram_mb: 3072, disk_gb: 20, cpu: 3, min_host_gb: 8,
        note: "For 8GB hosts, favouring guest responsiveness. 3GB costs about 3150MB of host against 2124MB at 2GB, but gives iOS room before jetsam starts killing background work — the usual cause of a guest feeling sluggish.",
    },
    VphoneProfile {
        id: "full",
        label: "Full",
        ram_mb: 6144, disk_gb: 20, cpu: 6, min_host_gb: 16,
        note: "For 16GB hosts. Host VM process lands near 5.5GB.",
    },
    VphoneProfile {
        id: "max",
        label: "Max",
        ram_mb: 8192, disk_gb: 20, cpu: 8, min_host_gb: 32,
        note: "vphone's own default. Measured host footprint 7.26GB trimmed, so this wants a 32GB host to stay comfortable alongside Xcode and the IDE.",
    },
];

fn total_mb() -> u64 {
    let mut sys = sysinfo::System::new();
    sys.refresh_memory();
    sys.total_memory() / (1024 * 1024)
}

fn cpu_count() -> u64 {
    std::thread::available_parallelism().map(|n| n.get() as u64).unwrap_or(4)
}

/// Ceiling that still leaves the host comfortable.
fn max_guest_mb() -> u64 {
    total_mb().saturating_sub(HOST_RESERVE_MB).clamp(MIN_GUEST_MB, MAX_GUEST_MB)
}

/// Ceiling reachable only with allow_overcommit; the host will swap up here.
fn absolute_max_guest_mb() -> u64 {
    total_mb().saturating_sub(HOST_MIN_RESERVE_MB).clamp(MIN_GUEST_MB, MAX_GUEST_MB)
}

/// Comfortable default for this host.
fn recommended_guest_mb() -> u64 {
    let gb = total_mb() / 1024;
    if gb <= 10 { 1536 } else if gb <= 20 { 4096 } else { MAX_GUEST_MB }
}

fn recommended_cpu() -> u64 {
    (cpu_count() / 2).clamp(2, 8)
}

/// The best profile this host can actually run.
fn default_profile_id() -> &'static str {
    let host_gb = total_mb() / 1024;
    let ceiling = max_guest_mb();
    PROFILES
        .iter()
        .filter(|p| host_gb >= p.min_host_gb && p.ram_mb <= ceiling)
        .next_back()
        .unwrap_or(&PROFILES[0])
        .id
}

pub struct Specs {
    pub cpu: u64,
    pub ram_mb: u64,
    pub disk_gb: u64,
}

fn clamp_specs(cpu: Option<u64>, ram_mb: Option<u64>, disk_gb: Option<u64>, overcommit: bool) -> Specs {
    let ceiling = if overcommit { absolute_max_guest_mb() } else { max_guest_mb() };
    Specs {
        cpu: cpu.unwrap_or_else(recommended_cpu).clamp(2, cpu_count()),
        ram_mb: ram_mb.unwrap_or_else(recommended_guest_mb).clamp(MIN_GUEST_MB, ceiling),
        disk_gb: disk_gb.unwrap_or(DEFAULT_DISK_GB).clamp(MIN_DISK_GB, MAX_DISK_GB),
    }
}

/// VPHONE_CLI points at an unpacked bundle in an arbitrary location; the rest
/// are the install locations vphone-launchpad uses, then loose binaries for a
/// build from source.
pub fn find_vphone_cli() -> Option<String> {
    let home = dirs::home_dir().unwrap_or_default();
    let mut candidates: Vec<std::path::PathBuf> = Vec::new();
    if let Ok(explicit) = std::env::var("VPHONE_CLI") {
        if !explicit.is_empty() {
            candidates.push(explicit.into());
        }
    }
    candidates.push(format!("/Applications/{BUNDLE_SUFFIX}").into());
    candidates.push(home.join(".vphone").join(BUNDLE_SUFFIX));
    candidates.push(home.join("Library/Application Support/VPhone").join(BUNDLE_SUFFIX));
    candidates.push(format!("/Applications/vphone-launchpad.app/Contents/Resources/{BUNDLE_SUFFIX}").into());
    candidates.push("/usr/local/bin/vphone-cli".into());
    candidates.push("/opt/homebrew/bin/vphone-cli".into());
    candidates.push(home.join(".vphone/bin/vphone-cli"));

    candidates
        .into_iter()
        .find(|p| p.exists())
        .map(|p| p.to_string_lossy().to_string())
}

/// Apple's Virtualization.framework guest support is macOS/Apple Silicon only.
fn supported_host() -> bool {
    cfg!(all(target_os = "macos", target_arch = "aarch64"))
}

/// Free space in GB on the volume holding `path`, via `df -k`. macOS-only path,
/// which is the only host vphone runs on anyway.
async fn free_disk_gb(path: &str) -> Option<u64> {
    let out = tokio::process::Command::new("df").args(["-k", path]).output().await.ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    // "Filesystem 1024-blocks Used Available Capacity ..." — Available is col 4.
    let avail_kb: u64 = text.lines().nth(1)?.split_whitespace().nth(3)?.parse().ok()?;
    Some(avail_kb / (1024 * 1024))
}

// ponytail: bind-then-close to pick a port, so another process could take it in
// the gap before vphone-cli binds. Retry the launch if that ever actually bites.
fn free_port() -> Result<u16, String> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    listener.local_addr().map(|a| a.port()).map_err(|e| e.to_string())
}

/// Run a one-shot CLI subcommand with a hard timeout.
async fn run(cli: &str, args: &[String], timeout_secs: u64) -> Result<String, String> {
    let fut = tokio::process::Command::new(cli).args(args).output();
    match tokio::time::timeout(std::time::Duration::from_secs(timeout_secs), fut).await {
        Err(_) => Err(format!("`vphone-cli {}` timed out after {timeout_secs}s", args.join(" "))),
        Ok(Err(e)) => Err(e.to_string()),
        Ok(Ok(out)) => {
            if out.status.success() {
                Ok(String::from_utf8_lossy(&out.stdout).to_string())
            } else {
                let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                Err(if err.is_empty() { format!("exit {:?}", out.status.code()) } else { err })
            }
        }
    }
}

/// All guest control goes through POST /v1/rpc. The daemon rejects any request
/// carrying an Origin header with 403, which is exactly what a webview fetch
/// would send — so these calls have to stay on this side.
async fn rpc_call(api_url: &str, token: &str, method: &str, params: Value) -> Result<Value, String> {
    let client = reqwest::Client::new();
    let resp = client
        .post(format!("{api_url}/v1/rpc"))
        .bearer_auth(token)
        .json(&json!({ "id": uuid::Uuid::new_v4().to_string(), "method": method, "params": params }))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("{}", resp.status()));
    }
    let body: Value = resp.json().await.map_err(|e| e.to_string())?;
    if let Some(err) = body.get("error").filter(|e| !e.is_null()) {
        return Err(err.to_string());
    }
    Ok(body.get("result").cloned().unwrap_or_else(|| json!({})))
}

/// Guests come up with Low Power Mode enabled, which throttles CPU/GPU clocks
/// and caps the display refresh — the wrong default for a development VM, since
/// it degrades exactly the animation smoothness the guest is used to evaluate.
/// Best effort: a guest that never reaches vphoned has bigger problems.
async fn disable_low_power(api_url: &str, token: &str) {
    let _ = reqwest::Client::new()
        .put(format!("{api_url}/v1/low-power-mode"))
        .bearer_auth(token)
        .json(&json!({ "enabled": false }))
        .send()
        .await;
}


// ─────────────────────────────────────────────────────────────────────────────
// System gesture geometry
//
// iPhone17,3 is a Face ID device: Home, App Switcher and Back are swipes, not
// buttons. `input.button {name:"home"}` is accepted and silently does nothing
// on it — verified against a live guest, where the foreground app never changed
// while the equivalent swipe did move the screen.
//
// Everything here works in screen POINTS and is derived from the live frame, so
// it stays correct across rotation and on a different guest model. It lives on
// this side so both shells share one copy.
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gesture {
    Home,
    Switcher,
    Back,
    ControlCenter,
}

impl Gesture {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "home" => Some(Gesture::Home),
            "switcher" => Some(Gesture::Switcher),
            "back" => Some(Gesture::Back),
            "controlCenter" | "control_center" => Some(Gesture::ControlCenter),
            _ => None,
        }
    }
}

/// `input.swipe` params for a system gesture, in points.
pub fn gesture_swipe(kind: Gesture, w: f64, h: f64) -> Value {
    let (x1, y1, x2, y2, seconds, steps) = match kind {
        // Must start on the very bottom edge; a fast, long travel completes the
        // transition instead of settling into the switcher.
        Gesture::Home => (w / 2.0, h - 1.0, w / 2.0, h * 0.32, 0.15, 40),
        // The same swipe, slower and shorter, is the app switcher.
        Gesture::Switcher => (w / 2.0, h - 1.0, w / 2.0, h * 0.55, 0.55, 40),
        // Back is an edge swipe and only triggers from the extreme left.
        Gesture::Back => (1.0, h / 2.0, w * 0.65, h / 2.0, 0.22, 30),
        Gesture::ControlCenter => (w - 20.0, 1.0, w - 20.0, h * 0.45, 0.25, 30),
    };
    json!({ "x1": x1, "y1": y1, "x2": x2, "y2": y2, "seconds": seconds, "steps": steps })
}

/// Wheel delta -> a scroll swipe, or None when the flick is too small to send.
pub fn wheel_swipe(delta_y: f64, w: f64, h: f64) -> Option<Value> {
    // Clamp so one aggressive flick cannot ask for a swipe longer than the screen.
    let delta = delta_y.clamp(-h * 0.6, h * 0.6);
    if delta.abs() < 8.0 {
        return None;
    }
    let mid = h / 2.0;
    // Wheel down moves content up, matching native scrolling.
    Some(json!({
        "x1": w / 2.0, "y1": mid + delta / 2.0,
        "x2": w / 2.0, "y2": mid - delta / 2.0,
        "seconds": 0.12, "steps": 20,
    }))
}

/// A drag becomes a swipe, a hold a long press, anything else a tap. Positions
/// are in points; `held_ms` is how long the pointer was down.
pub fn classify_press(
    start: (f64, f64),
    end: (f64, f64),
    held_ms: u64,
) -> (&'static str, Value) {
    let dist = ((end.0 - start.0).powi(2) + (end.1 - start.1).powi(2)).sqrt();
    if dist > 12.0 {
        return (
            "input.swipe",
            json!({
                "x1": start.0, "y1": start.1, "x2": end.0, "y2": end.1,
                "seconds": (held_ms as f64 / 1000.0).clamp(0.1, 1.0),
            }),
        );
    }
    if held_ms > 550 {
        return (
            "input.long_press",
            json!({ "x": end.0, "y": end.1, "seconds": held_ms as f64 / 1000.0 }),
        );
    }
    ("input.tap", json!({ "x": end.0, "y": end.1 }))
}


// ─────────────────────────────────────────────────────────────────────────────
// LAN pairing
//
// A guest does not have to run on the machine you are looking at. The capture
// loop, the RPCs and the gestures all address the guest through its API base
// URL, so a guest on another host works identically once its handshake is
// registered — the only local-only step is `launch_vm`.
//
// Pairing is one opaque code rather than three fields: it carries the label,
// the URL and the bearer token together, so the address never has to be typed
// or shown anywhere in the UI. The label is what every surface displays.
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pairing {
    /// Display name — this, and only this, is what the UI shows.
    pub label: String,
    pub url: String,
    pub token: String,
}

/// Encode a pairing as a single opaque code.
///
/// Base64 of `label\nurl\ntoken`. Not encryption — anyone holding the code
/// holds the token — but it keeps the host address off the screen and out of
/// screen recordings, and makes the whole handshake one copy/paste.
pub fn pairing_code(pairing: &Pairing) -> String {
    let joined = format!("{}\n{}\n{}", pairing.label, pairing.url, pairing.token);
    base64::engine::general_purpose::STANDARD.encode(joined.as_bytes())
}

pub fn parse_pairing_code(code: &str) -> Result<Pairing, String> {
    let trimmed = code.trim();
    if trimmed.is_empty() {
        return Err("No pairing code".into());
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(trimmed.as_bytes())
        .map_err(|_| "That does not look like a pairing code".to_string())?;
    let text = String::from_utf8(bytes).map_err(|_| "Corrupt pairing code".to_string())?;
    let mut parts = text.split('\n');
    let label = parts.next().unwrap_or_default().trim().to_string();
    let url = parts.next().unwrap_or_default().trim().to_string();
    let token = parts.next().unwrap_or_default().trim().to_string();
    if label.is_empty() || token.is_empty() || !url.starts_with("http") {
        return Err("Pairing code is incomplete".into());
    }
    Ok(Pairing { label, url, token })
}

/// This host's primary LAN address.
///
/// Found by asking the routing table which local address would be used to
/// reach a public host: a connected UDP socket sends nothing, so this needs no
/// network traffic and no extra dependency.
pub fn lan_address() -> Option<std::net::IpAddr> {
    let sock = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("8.8.8.8:80").ok()?;
    let addr = sock.local_addr().ok()?.ip();
    (!addr.is_loopback() && !addr.is_unspecified()).then_some(addr)
}


// ─────────────────────────────────────────────────────────────────────────────
// Installing an app into a guest
//
// Two routes, per vphone's own guidance, and `xcrun devicectl` is neither:
// it times out against these guests.
//
//   * **installd** — `ideviceinstaller -u <UDID> install App.ipa`. The route
//     Xcode takes, and the only one that exercises the install gate.
//   * **vphoned** — `apps.install {"path": "<guest path>"}`. Re-signs and
//     places the bundle itself, bypassing installd, and keeps the app's own
//     entitlements, so `get-task-allow` survives and the app stays debuggable.
//
// The second is what this drives, because it works over the same API as
// everything else — including from another machine. Two things to know: `path`
// is a path *inside the guest*, and vphoned deletes the file once it has
// installed it.
// ─────────────────────────────────────────────────────────────────────────────

/// Default guest SSH endpoint from vphone's docs. Present only once a
/// jailbreak bootstrap is installed (see `bootstrap.install`), which is why a
/// push failure names that rather than "scp failed".
pub const GUEST_SSH_PORT: u16 = 2222;
pub const GUEST_SSH_USER: &str = "mobile";

/// Where a pushed file lands, as `apps.install` must address it.
pub fn guest_tmp_path(file_name: &str) -> String {
    // Keep only the file name: a host path must never be pasted into a guest
    // path, and `..` must not survive the trip.
    let base = file_name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("app.ipa")
        .replace("..", "");
    format!("/private/var/tmp/{base}")
}

impl VphoneManager {
    /// Copy a host file into the guest over its SSH service.
    ///
    /// Requires the guest's sshd, which arrives with the jailbreak bootstrap.
    /// Returns the guest path the file now occupies.
    pub async fn push_to_guest(&self, host_path: &std::path::Path, port: u16) -> Result<String, String> {
        if !host_path.exists() {
            return Err(format!("{} does not exist", host_path.display()));
        }
        let name = host_path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .ok_or("that path has no file name")?;
        let guest_path = guest_tmp_path(&name);

        let out = tokio::process::Command::new("scp")
            .args([
                "-P",
                &port.to_string(),
                "-o",
                "BatchMode=yes",
                "-o",
                "StrictHostKeyChecking=accept-new",
                &host_path.to_string_lossy(),
                &format!("{GUEST_SSH_USER}@127.0.0.1:{guest_path}"),
            ])
            .output()
            .await
            .map_err(|e| format!("scp could not start: {e}"))?;

        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(format!(
                "Could not copy the app into the guest on port {port}: {err}. \
                 The guest needs its SSH service, which comes with the jailbreak \
                 bootstrap — install that from the Apps panel first."
            ));
        }
        Ok(guest_path)
    }

    /// Install a bundle already sitting inside the guest, and optionally launch
    /// it. Returns vphoned's result, which carries the bundle id.
    pub async fn install_guest_path(
        &self,
        name: &str,
        guest_path: &str,
        launch: bool,
    ) -> Result<Value, String> {
        let result = self
            .rpc(name, "apps.install", Some(json!({ "path": guest_path })))
            .await?;

        if launch {
            if let Some(bundle_id) = bundle_id_of(&result) {
                // Registration can lag the install by a moment; a failed launch
                // is reported rather than retried forever, since the install
                // itself already succeeded.
                let launched = self
                    .rpc(name, "apps.launch", Some(json!({ "bundle_id": bundle_id })))
                    .await;
                return Ok(json!({
                    "install": result,
                    "launch": match launched {
                        Ok(v) => v,
                        Err(e) => json!({ "error": e }),
                    },
                }));
            }
        }
        Ok(json!({ "install": result }))
    }

    /// Push a host `.ipa`/`.app` into the guest and install it.
    pub async fn install_host_app(
        &self,
        name: &str,
        host_path: &std::path::Path,
        launch: bool,
    ) -> Result<Value, String> {
        let guest_path = self.push_to_guest(host_path, GUEST_SSH_PORT).await?;
        self.install_guest_path(name, &guest_path, launch).await
    }
}

/// Bundle id out of an `apps.install` result, whatever key it used.
pub fn bundle_id_of(result: &Value) -> Option<String> {
    ["bundle_id", "bundleID", "bundleId", "identifier"]
        .iter()
        .find_map(|k| result.get(*k).and_then(|v| v.as_str()))
        .map(String::from)
}


/// Which route an install should take.
///
/// vphoned's `apps.install` needs the file inside the guest first, which needs
/// the guest's sshd — present only with a jailbreak bootstrap. `ideviceinstaller`
/// needs none of that but only works from the machine the guest runs on, since
/// it speaks usbmux locally. So: prefer installd when its tool is there and the
/// guest is local, and fall back to vphoned otherwise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallRoute {
    /// `ideviceinstaller` — the route Xcode takes; no bootstrap needed.
    Installd,
    /// vphoned `apps.install` — needs guest SSH, keeps the app's entitlements.
    Vphoned,
}

pub fn choose_install_route(
    installd_available: bool,
    guest_is_local: bool,
    keep_entitlements: bool,
) -> InstallRoute {
    // A debuggable build has to keep `get-task-allow`, which only the vphoned
    // route preserves — that is worth the bootstrap requirement.
    if keep_entitlements {
        return InstallRoute::Vphoned;
    }
    if installd_available && guest_is_local {
        InstallRoute::Installd
    } else {
        InstallRoute::Vphoned
    }
}

/// Is `ideviceinstaller` on PATH?
pub fn installd_tool_available() -> bool {
    crate::domain::services::runtime_env::which("ideviceinstaller").is_ok()
}

impl VphoneManager {
    /// True when this guest was launched here rather than attached over the
    /// network — usbmux tooling only reaches local guests.
    pub fn is_local_guest(&self, name: &str) -> bool {
        self.api_of(name)
            .map(|(url, _)| url.contains("127.0.0.1") || url.contains("localhost"))
            .unwrap_or(false)
    }

    /// Install through installd, the way Xcode does. Needs `ideviceinstaller`
    /// and a guest on this machine; no jailbreak bootstrap.
    pub async fn install_via_installd(
        &self,
        host_path: &std::path::Path,
        udid: Option<&str>,
    ) -> Result<Value, String> {
        if !installd_tool_available() {
            return Err(
                "ideviceinstaller is not installed. `brew install libimobiledevice ideviceinstaller`, \
                 or install through vphoned instead (needs the guest's jailbreak bootstrap)."
                    .into(),
            );
        }
        let mut args: Vec<String> = Vec::new();
        if let Some(udid) = udid {
            args.push("-u".into());
            args.push(udid.to_string());
        }
        args.push("install".into());
        args.push(host_path.to_string_lossy().to_string());

        let out = tokio::process::Command::new("ideviceinstaller")
            .args(&args)
            .output()
            .await
            .map_err(|e| format!("ideviceinstaller could not start: {e}"))?;
        let stdout = String::from_utf8_lossy(&out.stdout).to_string();
        let stderr = String::from_utf8_lossy(&out.stderr).to_string();
        if !out.status.success() {
            return Err(format!(
                "Install failed: {}",
                if stderr.trim().is_empty() { stdout.trim() } else { stderr.trim() }
            ));
        }
        Ok(json!({ "ok": true, "route": "installd", "stdout": stdout }))
    }

    /// First UDID `idevice_id -l` reports, when exactly one guest is attached.
    pub async fn local_udid(&self) -> Option<String> {
        let out = tokio::process::Command::new("idevice_id")
            .arg("-l")
            .output()
            .await
            .ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        let ids: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
        // With several devices attached, guessing which one is the guest would
        // install into somebody's real phone.
        (ids.len() == 1).then(|| ids[0].to_string())
    }

    /// Install a host app, choosing the route that can actually work here.
    ///
    /// `keep_entitlements` forces the vphoned route, which is what a debuggable
    /// build needs.
    pub async fn install_app(
        &self,
        name: &str,
        host_path: &std::path::Path,
        launch: bool,
        keep_entitlements: bool,
    ) -> Result<Value, String> {
        let route = choose_install_route(
            installd_tool_available(),
            self.is_local_guest(name),
            keep_entitlements,
        );
        match route {
            InstallRoute::Installd => {
                let udid = self.local_udid().await;
                let installed = self.install_via_installd(host_path, udid.as_deref()).await;
                match installed {
                    Ok(v) => Ok(v),
                    // installd refuses unsigned or mis-entitled bundles; the
                    // vphoned route re-signs, so it is worth trying before
                    // reporting failure.
                    Err(first) => match self.install_host_app(name, host_path, launch).await {
                        Ok(v) => Ok(v),
                        Err(second) => Err(format!("{first} · vphoned route also failed: {second}")),
                    },
                }
            }
            InstallRoute::Vphoned => self.install_host_app(name, host_path, launch).await,
        }
    }
}

/// Live handshake for one guest: API base URL and bearer token.
type Handshake = (String, String);

/// One captured guest frame. `jpeg` is ready to hand to an image decoder;
/// `scale` is the guest's points-per-pixel, which ships with every frame so a
/// rotation cannot leave a stale ratio behind.
#[derive(Clone)]
pub struct Frame {
    pub jpeg: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub scale: u32,
    /// Monotonic per-VM counter, so a poller can tell a new frame from a repeat
    /// without comparing pixels.
    pub seq: u64,
}

#[derive(Default)]
pub struct VphoneManager {
    /// VM name -> live API handshake, set once the guest answers an authorized
    /// request. The token stays here; callers only ever pass a VM name.
    api: Arc<Mutex<HashMap<String, Handshake>>>,
    /// VM name -> capture-loop stop flag.
    captures: Mutex<HashMap<String, Arc<AtomicBool>>>,
    /// Latest frame per VM, polled by the UI.
    frames: Arc<Mutex<HashMap<String, Frame>>>,
    /// Extra delay between frames, per guest. Zero by default, local or remote:
    /// the capture loop pipelines several requests at once and the measured
    /// source/LAN ceiling (~26-35fps of full JPEG) is the real cap. Left
    /// adjustable per guest so a genuinely weak link can be throttled back.
    pacing_ms: Arc<Mutex<HashMap<String, u64>>>,
    /// Exit code of the last VM that died, so a panel can report it. Arc so the
    /// process watcher thread can outlive the call that spawned it.
    last_exit: Arc<Mutex<Option<(String, Option<i32>)>>>,
}

/// Process-wide manager. The gpui panels have no `EditorState`, so they reach
/// it here.
pub fn manager() -> Arc<VphoneManager> {
    static MANAGER: std::sync::OnceLock<Arc<VphoneManager>> = std::sync::OnceLock::new();
    MANAGER.get_or_init(|| Arc::new(VphoneManager::new())).clone()
}

impl VphoneManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// `(vm, exit code)` of the last guest that died, taken once.
    pub fn take_last_exit(&self) -> Option<(String, Option<i32>)> {
        self.last_exit.lock().ok()?.take()
    }

    fn api_of(&self, name: &str) -> Option<Handshake> {
        self.api.lock().ok()?.get(name).cloned()
    }

    /// Delay between captured frames for one guest, in milliseconds.
    pub fn set_capture_pacing(&self, name: &str, ms: u64) {
        if let Ok(mut p) = self.pacing_ms.lock() {
            p.insert(name.to_string(), ms);
        }
    }

    pub fn capture_pacing(&self, name: &str) -> u64 {
        self.pacing_ms
            .lock()
            .ok()
            .and_then(|p| p.get(name).copied())
            .unwrap_or(CAPTURE_FAST_MS)
    }

    /// Register a guest that is already running somewhere else.
    ///
    /// Keyed by the pairing's label, so every later call — capture, rpc,
    /// gestures — addresses it by the display name and the URL stays internal.
    pub fn attach_remote(&self, pairing: Pairing) -> Result<(), String> {
        {
            let mut api = self.api.lock().map_err(|_| "handshake registry poisoned")?;
            api.insert(pairing.label.clone(), (pairing.url, pairing.token));
        }
        // Over a network, 15fps steady beats 25fps in bursts.
        self.set_capture_pacing(&pairing.label, REMOTE_PACING_MS);
        Ok(())
    }

    /// Forget a remote guest without touching the guest itself.
    pub fn detach(&self, name: &str) {
        self.stop_capture(name);
        if let Ok(mut api) = self.api.lock() {
            api.remove(name);
        }
        if let Ok(mut frames) = self.frames.lock() {
            frames.remove(name);
        }
    }

    /// A pairing code for a guest running here, for another machine to attach
    /// to. `label` is what the other end will display.
    ///
    /// The guest must have been launched with `share_on_lan`, otherwise its API
    /// is bound to loopback and nothing off this host can reach it.
    pub fn pairing_for(&self, name: &str, label: &str) -> Result<String, String> {
        let (url, token) = self.api_of(name).ok_or("guest API not ready")?;
        let lan = lan_address().ok_or("no LAN address on this host")?;
        // Swap the loopback/wildcard host for the routable one; the port and
        // scheme come from the live handshake.
        let port = url.rsplit(':').next().unwrap_or("0");
        let url = format!("http://{lan}:{port}");
        Ok(pairing_code(&Pairing {
            label: label.to_string(),
            url,
            token,
        }))
    }

    pub fn is_api_ready(&self, name: &str) -> bool {
        self.api_of(name).is_some()
    }

    /// Latest frame for `name`, or None before the first one lands.
    pub fn latest_frame(&self, name: &str) -> Option<Frame> {
        self.frames.lock().ok()?.get(name).cloned()
    }

    /// Names of guests whose API has answered — what a shell lists as "live".
    pub fn live_vms(&self) -> Vec<String> {
        self.api.lock().map(|a| a.keys().cloned().collect()).unwrap_or_default()
    }

    pub fn status(&self) -> Value {
        let cli = find_vphone_cli();
        let host_gb = total_mb() / 1024;
        let ceiling = max_guest_mb();
        json!({
            "installed": cli.is_some(),
            "path": cli,
            "supportedHost": supported_host(),
            "platform": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "systemRamGB": host_gb,
            "cpuCount": cpu_count(),
            "limits": {
                "minGuestMB": MIN_GUEST_MB,
                "maxGuestMB": ceiling,
                "absoluteMaxGuestMB": absolute_max_guest_mb(),
                "minDiskGB": MIN_DISK_GB,
                "maxDiskGB": MAX_DISK_GB,
            },
            "recommended": {
                "cpu": recommended_cpu(),
                "ramMB": recommended_guest_mb(),
                "diskGB": DEFAULT_DISK_GB,
            },
            "profiles": PROFILES.iter().map(|p| json!({
                "id": p.id,
                "label": p.label,
                "ramMB": p.ram_mb,
                "diskGB": p.disk_gb,
                "cpu": p.cpu,
                "minHostGB": p.min_host_gb,
                "note": p.note,
                // A profile the host cannot honour is still shown, but only
                // selectable behind overcommit, so the reason stays visible
                // instead of the option silently vanishing.
                "fitsHost": host_gb >= p.min_host_gb && p.ram_mb <= ceiling,
            })).collect::<Vec<_>>(),
            "defaultProfile": default_profile_id(),
        })
    }

    pub async fn list_vms(&self) -> Result<String, String> {
        let cli = find_vphone_cli().ok_or("vphone-cli not found")?;
        run(&cli, &["vm".into(), "list".into(), "--json".into()], 10).await
    }

    /// Names from `vm list --json`, whatever shape the CLI wrapped them in.
    pub async fn vm_names(&self) -> Result<Vec<String>, String> {
        let raw = self.list_vms().await?;
        let parsed: Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
        let rows = parsed
            .as_array()
            .or_else(|| parsed.get("machines").and_then(|m| m.as_array()))
            .cloned()
            .unwrap_or_default();
        Ok(rows
            .iter()
            .filter_map(|r| {
                r.as_str()
                    .map(|s| s.to_string())
                    .or_else(|| r.get("name").and_then(|n| n.as_str()).map(|s| s.to_string()))
            })
            .collect())
    }

    /// `vm new` builds an empty bundle with the given specs. Memory is MB, disk GB.
    pub async fn create_vm(
        &self,
        name: &str,
        cpu: Option<u64>,
        ram_mb: Option<u64>,
        disk_gb: Option<u64>,
        allow_overcommit: bool,
        lean: bool,
    ) -> Result<Value, String> {
        let cli = find_vphone_cli().ok_or("vphone-cli not found")?;
        let s = clamp_specs(cpu, ram_mb, disk_gb, allow_overcommit);

        // Fail in a second rather than twenty minutes into the pipeline.
        let home = dirs::home_dir().unwrap_or_default().join(".vphone");
        let needed = CFW_FREE_GB + RESTORE_TREE_GB;
        if let Some(free) = free_disk_gb(&home.to_string_lossy()).await {
            if free < needed {
                return Err(format!(
                    "Not enough free disk to build: {free}GB available, {needed}GB needed. \
                     cfw install alone requires {CFW_FREE_GB}GB free and the restore tree takes about \
                     {RESTORE_TREE_GB}GB before it. This is a build-time requirement only — the finished \
                     VM occupies about 16GB. Delete an unused template (vm template list shows what each holds)."
                ));
            }
        }

        let mut args: Vec<String> = vec![
            "vm".into(), "new".into(), name.into(),
            "--cpu".into(), s.cpu.to_string(),
            "--memory".into(), s.ram_mb.to_string(),
            "--disk-size".into(), s.disk_gb.to_string(),
        ];
        if lean {
            args.extend(LEAN_CREATE_FLAGS.iter().map(|f| f.to_string()));
        }
        let stdout = run(&cli, &args, 600).await?;
        Ok(json!({
            "ok": true,
            "stdout": stdout,
            "specs": { "cpu": s.cpu, "ramMB": s.ram_mb, "diskGB": s.disk_gb, "lean": lean },
        }))
    }

    /// Specs live on the VM bundle, so `vm launch` takes no --memory.
    ///
    /// Headless by default: both shells render polled guest screenshots, so
    /// vphone's own VM window, its Metal surface and ProMotion compositing are
    /// pure overhead here. Touch injection and screen capture keep working
    /// headless.
    /// `share_on_lan` binds the guest API to every interface instead of
    /// loopback, so another machine can attach with a pairing code. The bearer
    /// token is then the only thing between the LAN and the guest, which is why
    /// it is opt-in rather than the default.
    pub fn launch_vm(&self, name: &str, headless: bool, share_on_lan: bool) -> Result<Value, String> {
        let cli = find_vphone_cli().ok_or("vphone-cli not found")?;

        // Both halves of the handshake are chosen here rather than scraped back
        // out of the CLI's output. vphone-vm prints the API address and bearer
        // token about 900 lines into the boot serial dump, so matching a 64-hex
        // token against that stream is a coin flip. vphone-cli takes the token
        // from VPHONE_API_TOKEN and the address from --api-listen, which makes
        // both known before the guest exists.
        let port = free_port()?;
        let bind = if share_on_lan { "0.0.0.0" } else { "127.0.0.1" };
        // Requests always go to loopback from this host, whatever it is bound to.
        let api_url = format!("http://127.0.0.1:{port}");
        let api_token: String = {
            let mut rng = rand::thread_rng();
            (0..32).map(|_| format!("{:02x}", rng.gen::<u8>())).collect()
        };

        let mut args = vec![
            "vm".to_string(), "launch".into(), name.into(),
            "--api-listen".into(), format!("{bind}:{port}"),
        ];
        if headless {
            args.push("--headless".into());
        }

        // std::process rather than tokio::process on purpose: the child is
        // waited on from a plain thread, so it must not be bound to whichever
        // runtime happened to call this.
        let mut child = std::process::Command::new(&cli)
            .args(&args)
            .env("VPHONE_API_TOKEN", &api_token)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("failed to launch vphone-cli: {e}"))?;

        // A launch that dies on its own argv — `--no-graphics` was accepted for
        // weeks while the CLI rejected it — is otherwise a silent exit code.
        let tail = Arc::new(Mutex::new(String::new()));
        if let Some(stderr) = child.stderr.take() {
            let tail = tail.clone();
            std::thread::spawn(move || {
                use std::io::Read;
                let mut stderr = stderr;
                let mut buf = [0u8; 4096];
                while let Ok(n) = stderr.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    if let Ok(mut t) = tail.lock() {
                        t.push_str(&String::from_utf8_lossy(&buf[..n]));
                        let len = t.len();
                        if len > 2000 {
                            *t = t[len - 2000..].to_string();
                        }
                    }
                }
            });
        }

        let exited = Arc::new(AtomicBool::new(false));
        {
            let name = name.to_string();
            let exited = exited.clone();
            let api = self.api.clone();
            let frames = self.frames.clone();
            let last_exit = self.last_exit.clone();
            std::thread::spawn(move || {
                let code = child.wait().ok().and_then(|s| s.code());
                exited.store(true, Ordering::SeqCst);
                if let Some(code) = code.filter(|c| *c != 0) {
                    let t = tail.lock().map(|t| t.trim().to_string()).unwrap_or_default();
                    eprintln!("[vphone] \"{name}\" exited {code}: {t}");
                }
                if let Ok(mut api) = api.lock() {
                    api.remove(&name);
                }
                if let Ok(mut frames) = frames.lock() {
                    frames.remove(&name);
                }
                if let Ok(mut slot) = last_exit.lock() {
                    *slot = Some((name, code));
                }
            });
        }

        // The port answers 401 as soon as the proxy binds, minutes before
        // vphoned inside the guest does, so readiness is a real authorized
        // round trip.
        {
            let name = name.to_string();
            let api_slot = self.api.clone();
            spawn_detached(async move {
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(API_WAIT_SECS);
                let client = reqwest::Client::new();
                while !exited.load(Ordering::SeqCst) && std::time::Instant::now() < deadline {
                    let ok = client
                        .get(format!("{api_url}/v1/device"))
                        .bearer_auth(&api_token)
                        .send()
                        .await
                        .map(|r| r.status().is_success())
                        .unwrap_or(false);
                    if ok {
                        disable_low_power(&api_url, &api_token).await;
                        if let Ok(mut slot) = api_slot.lock() {
                            slot.insert(name.clone(), (api_url.clone(), api_token.clone()));
                        }
                        return;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(API_POLL_MS)).await;
                }
            });
        }

        Ok(json!({ "ok": true }))
    }

    pub async fn stop_vm(&self, name: &str) -> Result<Value, String> {
        let cli = find_vphone_cli().ok_or("vphone-cli not found")?;
        self.stop_capture(name);
        if let Ok(mut api) = self.api.lock() {
            api.remove(name);
        }
        if let Ok(mut frames) = self.frames.lock() {
            frames.remove(name);
        }
        let stdout = run(&cli, &["vm".into(), "stop".into(), name.into()], 30).await?;
        Ok(json!({ "ok": true, "stdout": stdout }))
    }

    pub async fn rpc(&self, name: &str, method: &str, params: Option<Value>) -> Result<Value, String> {
        let (url, token) = self.api_of(name).ok_or("guest API not ready")?;
        rpc_call(&url, &token, method, params.unwrap_or_else(|| json!({}))).await
    }

    /// Guest screen size in POINTS, which is what every `input.*` RPC expects —
    /// frames are native pixels (1290x2796 against 430x932 points), so sending
    /// pixels puts every tap at 3x the intended offset.
    pub async fn screen_points(&self, name: &str) -> Result<(u32, u32), String> {
        let r = self.rpc(name, "device.screen", None).await?;
        let w = r.get("width").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
        let h = r.get("height").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
        if w == 0 || h == 0 {
            return Err("device.screen returned no size".into());
        }
        Ok((w, h))
    }

    /// Run a system gesture, sized from the guest's own point-space screen.
    ///
    /// Guests auto-lock after 30s and injected input is silently swallowed while
    /// the screen is off — it reports success and nothing happens. Unlock first
    /// so a gesture is never a no-op.
    pub async fn gesture(&self, name: &str, kind: Gesture) -> Result<Value, String> {
        let (w, h) = self.screen_points(name).await?;
        let _ = self.rpc(name, "screen.unlock", Some(json!({ "timeout": 10 }))).await;
        self.rpc(name, "input.swipe", Some(gesture_swipe(kind, w as f64, h as f64))).await
    }

    /// Pointer release -> tap, long press or swipe, in guest points.
    pub async fn press(
        &self,
        name: &str,
        start: (f64, f64),
        end: (f64, f64),
        held_ms: u64,
    ) -> Result<Value, String> {
        let (method, params) = classify_press(start, end, held_ms);
        self.rpc(name, method, Some(params)).await
    }

    /// Accumulated wheel delta -> one scroll swipe. A flick too small to send
    /// is a no-op rather than an error.
    pub async fn scroll(&self, name: &str, delta_y: f64) -> Result<Value, String> {
        let (w, h) = self.screen_points(name).await?;
        match wheel_swipe(delta_y, w as f64, h as f64) {
            Some(params) => self.rpc(name, "input.swipe", Some(params)).await,
            None => Ok(json!({ "ok": true, "skipped": true })),
        }
    }

    /// Poll `screen.screenshot` and park each frame in the pollable slot.
    /// Idempotent: an existing loop is replaced.
    pub fn start_capture(&self, name: &str) -> Result<(), String> {
        let (url, token) = self.api_of(name).ok_or("guest API not ready")?;
        self.stop_capture(name);
        let stop = Arc::new(AtomicBool::new(false));
        self.captures
            .lock()
            .map_err(|_| "capture registry poisoned")?
            .insert(name.to_string(), stop.clone());

        let name = name.to_string();
        let frames = self.frames.clone();
        let pacing = self.capture_pacing(&name);
        // The capture loop uses tokio::time::sleep and tokio::task::yield_now,
        // which need a runtime. The GPUI render thread's runtime may be a
        // current-thread runtime that never polls spawned futures, so we
        // always run the capture loop on a dedicated thread with its own
        // current-thread runtime.
        let _ = std::thread::Builder::new()
            .name(format!("vphone-capture-{name}"))
            .spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("vphone capture: failed to build tokio runtime");
                rt.block_on(async move {
                    use std::sync::atomic::AtomicU64;
                    let seq = std::sync::Arc::new(AtomicU64::new(0));
                    // Keep a second screenshot request in flight while the
                    // first transfers over the LAN, so network latency overlaps
                    // the guest's next encode. The guest is the hard cap here:
                    // measured, it sustains only ~6-8fps because screen.screenshot
                    // re-encodes a full 1290x2796 JPEG on the guest's 3 CPUs, and
                    // vphoned exposes no scale/quality/format param to make the
                    // frame cheaper and no video stream. More than 2 in flight
                    // just contends those CPUs and lowers the rate, so 2 is the
                    // measured sweet spot. Newest seq wins in the slot, so a
                    // response that lands out of order never replaces a newer one.
                    const CONCURRENCY: usize = 2;
                    let _ = std::fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(std::env::temp_dir().join("vphone_capture_debug.txt"))
                        .and_then(|mut f| {
                            use std::io::Write;
                            f.write_all(
                                format!("capture: started for '{name}' url={url} x{CONCURRENCY}\n")
                                    .as_bytes(),
                            )
                        });
                    let mut set = tokio::task::JoinSet::new();
                    for _ in 0..CONCURRENCY {
                        let url = url.clone();
                        let token = token.clone();
                        let name = name.clone();
                        let frames = frames.clone();
                        let stop = stop.clone();
                        let seq = seq.clone();
                        set.spawn(async move {
                            let mut err_count: u32 = 0;
                            while !stop.load(Ordering::SeqCst) {
                                match rpc_call(&url, &token, "screen.screenshot", json!({})).await {
                                    Ok(result) => {
                                        err_count = 0;
                                        let b64 = ["data", "image", "base64"]
                                            .iter()
                                            .find_map(|k| result.get(*k).and_then(|v| v.as_str()));
                                        if let Some(jpeg) = b64.and_then(|b| {
                                            base64::engine::general_purpose::STANDARD.decode(b).ok()
                                        }) {
                                            let s = seq.fetch_add(1, Ordering::SeqCst) + 1;
                                            let width = result.get("width").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                                            let height = result.get("height").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                                            let scale = result.get("coordinate_scale").and_then(|v| v.as_u64()).unwrap_or(3) as u32;
                                            if let Ok(mut slot) = frames.lock() {
                                                let newer = slot.get(&name).map(|f| s > f.seq).unwrap_or(true);
                                                if newer {
                                                    slot.insert(name.clone(), Frame { jpeg, width, height, scale, seq: s });
                                                }
                                            }
                                            if s == 1 {
                                                let _ = std::fs::OpenOptions::new()
                                                    .create(true)
                                                    .append(true)
                                                    .open(std::env::temp_dir().join("vphone_capture_debug.txt"))
                                                    .and_then(|mut f| {
                                                        use std::io::Write;
                                                        f.write_all(format!(
                                                            "capture: first frame written ({width}x{height} scale={scale})\n"
                                                        ).as_bytes())
                                                    });
                                            }
                                        }
                                    }
                                    Err(e) => {
                                        err_count += 1;
                                        if err_count <= 3 {
                                            let _ = std::fs::OpenOptions::new()
                                                .create(true)
                                                .append(true)
                                                .open(std::env::temp_dir().join("vphone_capture_debug.txt"))
                                                .and_then(|mut f| {
                                                    use std::io::Write;
                                                    f.write_all(format!("capture: RPC error #{err_count}: {e}\n").as_bytes())
                                                });
                                        }
                                        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                                    }
                                }
                                if pacing > 0 {
                                    tokio::time::sleep(std::time::Duration::from_millis(pacing)).await;
                                } else {
                                    tokio::task::yield_now().await;
                                }
                            }
                        });
                    }
                    while set.join_next().await.is_some() {}
                    });
                })
                .expect("vphone capture: failed to spawn thread");
        Ok(())
    }

    pub fn stop_capture(&self, name: &str) {
        if let Ok(mut caps) = self.captures.lock() {
            if let Some(flag) = caps.remove(name) {
                flag.store(true, Ordering::SeqCst);
            }
        }
    }

    pub fn is_capturing(&self, name: &str) -> bool {
        self.captures.lock().map(|c| c.contains_key(name)).unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;


    #[test]
    fn pairing_round_trips_and_hides_the_address() {
        let p = Pairing {
            label: "Studio iPhone".into(),
            url: "http://192.168.1.42:51234".into(),
            token: "deadbeef".into(),
        };
        let code = pairing_code(&p);
        // Nothing legible on screen: no host, no port, no token.
        assert!(!code.contains("192.168"));
        assert!(!code.contains("deadbeef"));
        assert!(!code.contains(':'));
        assert_eq!(parse_pairing_code(&code), Ok(p));
    }

    #[test]
    fn a_bad_pairing_code_is_refused_not_guessed() {
        assert!(parse_pairing_code("").is_err());
        assert!(parse_pairing_code("   ").is_err());
        assert!(parse_pairing_code("not base64 !!").is_err());
        // Decodes, but is missing fields.
        let short = base64::engine::general_purpose::STANDARD.encode(b"only-a-label");
        assert!(parse_pairing_code(&short).is_err());
        // A URL that is not a URL.
        let bad_url = base64::engine::general_purpose::STANDARD
            .encode(b"label\nnot-a-url\ntoken");
        assert!(parse_pairing_code(&bad_url).is_err());
    }

    #[test]
    fn capture_is_unpaced_by_default_and_stays_adjustable() {
        let m = VphoneManager::new();
        // An unknown guest reports the default (unpaced; the pipeline sets the rate).
        assert_eq!(m.capture_pacing("nothing"), CAPTURE_FAST_MS);
        m.attach_remote(Pairing {
            label: "Studio iPhone".into(),
            url: "http://10.0.0.5:9000".into(),
            token: "t".into(),
        })
        .unwrap();
        assert_eq!(m.capture_pacing("Studio iPhone"), REMOTE_PACING_MS);
        // Still adjustable, so a genuinely weak link can be throttled back.
        m.set_capture_pacing("Studio iPhone", 200);
        assert_eq!(m.capture_pacing("Studio iPhone"), 200);
    }

    #[test]
    fn attach_remote_registers_by_label() {
        let m = VphoneManager::new();
        assert!(!m.is_api_ready("Studio iPhone"));
        m.attach_remote(Pairing {
            label: "Studio iPhone".into(),
            url: "http://10.0.0.5:9000".into(),
            token: "t".into(),
        })
        .unwrap();
        // Addressable by the display name, which is all the UI ever holds.
        assert!(m.is_api_ready("Studio iPhone"));
        assert!(m.live_vms().contains(&"Studio iPhone".to_string()));

        m.detach("Studio iPhone");
        assert!(!m.is_api_ready("Studio iPhone"));
    }


    #[test]
    fn guest_paths_are_built_from_the_file_name_only() {
        assert_eq!(guest_tmp_path("App.ipa"), "/private/var/tmp/App.ipa");
        // A host path must not leak into the guest path.
        assert_eq!(
            guest_tmp_path("/Users/me/build/Runner.ipa"),
            "/private/var/tmp/Runner.ipa"
        );
        assert_eq!(
            guest_tmp_path("C:\\builds\\Runner.ipa"),
            "/private/var/tmp/Runner.ipa"
        );
        // And traversal cannot survive it.
        assert!(!guest_tmp_path("../../etc/passwd").contains(".."));
    }

    #[test]
    fn bundle_id_is_found_whatever_the_key_is_called() {
        assert_eq!(
            bundle_id_of(&json!({ "bundle_id": "com.example.app" })).as_deref(),
            Some("com.example.app")
        );
        assert_eq!(
            bundle_id_of(&json!({ "bundleID": "com.example.app" })).as_deref(),
            Some("com.example.app")
        );
        // No id means no launch attempt, rather than launching something wrong.
        assert!(bundle_id_of(&json!({ "status": "ok" })).is_none());
    }


    #[test]
    fn install_route_is_chosen_by_what_can_actually_work() {
        // Stock local guest with the tool present: installd, no bootstrap needed.
        assert_eq!(
            choose_install_route(true, true, false),
            InstallRoute::Installd
        );
        // Guest on another machine: usbmux cannot reach it.
        assert_eq!(
            choose_install_route(true, false, false),
            InstallRoute::Vphoned
        );
        // Tool missing: vphoned is the only route left.
        assert_eq!(
            choose_install_route(false, true, false),
            InstallRoute::Vphoned
        );
        // A debuggable build must keep get-task-allow, which only vphoned does.
        assert_eq!(
            choose_install_route(true, true, true),
            InstallRoute::Vphoned
        );
    }

    #[test]
    fn locality_follows_the_handshake_url() {
        let m = VphoneManager::new();
        // Unknown guest is not assumed local.
        assert!(!m.is_local_guest("nothing"));
        m.attach_remote(Pairing {
            label: "Remote".into(),
            url: "http://192.168.1.9:5000".into(),
            token: "t".into(),
        })
        .unwrap();
        assert!(!m.is_local_guest("Remote"));
        m.attach_remote(Pairing {
            label: "Here".into(),
            url: "http://127.0.0.1:5000".into(),
            token: "t".into(),
        })
        .unwrap();
        assert!(m.is_local_guest("Here"));
    }

    #[test]
    fn clamp_respects_overcommit_ceiling() {
        let safe = clamp_specs(Some(99), Some(999_999), Some(9_999), false);
        assert_eq!(safe.ram_mb, max_guest_mb());
        assert_eq!(safe.disk_gb, MAX_DISK_GB);
        assert!(safe.cpu <= cpu_count());

        let over = clamp_specs(None, Some(999_999), None, true);
        assert_eq!(over.ram_mb, absolute_max_guest_mb());
        assert!(over.ram_mb >= safe.ram_mb);

        // A too-small ask still clears the guest floor.
        assert_eq!(clamp_specs(Some(0), Some(16), Some(1), false).ram_mb, MIN_GUEST_MB);
        assert_eq!(clamp_specs(None, None, Some(1), false).disk_gb, MIN_DISK_GB);
    }

    #[test]
    fn gestures_start_on_the_right_edge() {
        // Point space of a 1290x2796 @3x guest.
        let (w, h) = (430.0, 932.0);
        let home = gesture_swipe(Gesture::Home, w, h);
        let switcher = gesture_swipe(Gesture::Switcher, w, h);
        assert_eq!(home["y1"], json!(h - 1.0));
        assert_eq!(switcher["y1"], json!(h - 1.0));
        // Same origin; the switcher is the slower, shorter travel.
        assert!(switcher["y2"].as_f64().unwrap() > home["y2"].as_f64().unwrap());
        assert!(switcher["seconds"].as_f64().unwrap() > home["seconds"].as_f64().unwrap());
        assert_eq!(gesture_swipe(Gesture::Back, w, h)["x1"], json!(1.0));

        // Wheel noise is dropped and a flick stays on screen, moving content up.
        assert!(wheel_swipe(4.0, w, h).is_none());
        let big = wheel_swipe(99_999.0, w, h).unwrap();
        let (y1, y2) = (big["y1"].as_f64().unwrap(), big["y2"].as_f64().unwrap());
        assert!((y2 - y1).abs() <= h * 0.6 + 0.01);
        assert!(y2 < y1);

        assert_eq!(classify_press((10.0, 10.0), (11.0, 11.0), 10).0, "input.tap");
        assert_eq!(classify_press((10.0, 10.0), (11.0, 11.0), 900).0, "input.long_press");
        assert_eq!(classify_press((10.0, 10.0), (200.0, 400.0), 100).0, "input.swipe");
    }

    #[test]
    fn default_profile_fits_this_host() {
        let id = default_profile_id();
        let p = PROFILES.iter().find(|p| p.id == id).expect("known profile");
        // Either it fits, or this host is below even the smallest profile and
        // we fell back to Standard.
        assert!(total_mb() / 1024 >= p.min_host_gb || p.id == "standard");
    }
}
