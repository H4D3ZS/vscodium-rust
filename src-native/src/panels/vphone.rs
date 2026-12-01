//! vPhone — real iOS guests in the native shell.
//!
//! The engine side (`::engine::domain::mobile::vphone`) owns the VM
//! lifecycle, the guest API handshake and the capture loop; it parks every
//! frame as JPEG bytes in a pollable slot. This panel polls that slot, decodes
//! changed frames into a `RenderImage`, and maps pointer input back into guest
//! points.
//!
//! Guests are macOS/Apple-Silicon only (Virtualization.framework), so on any
//! other host the panel explains that instead of offering dead buttons.

use crate::app_state::HadesNativeState;
use crate::ui::icons::{icon_12, IconName};
use crate::HadesAppView;
use gpui_kit::gpui::*;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, RwLock};
use ::engine::domain::mobile::vphone_cli::{self as vphone, Gesture};

/// Everything the panel draws. Background threads write it; `render` reads it.
#[derive(Clone)]
pub struct VphoneUi {
    pub status: String,
    pub installed: bool,
    pub supported: bool,
    pub host_gb: u64,
    pub platform: String,
    pub vms: Vec<String>,
    pub selected: Option<String>,
    pub streaming: bool,
    /// Headless on by default: this panel streams guest screenshots either way,
    /// so vphone's own VM window and its Metal surface are pure overhead.
    pub headless: bool,
    pub lean: bool,
    /// Guest screen in POINTS — what every `input.*` RPC expects.
    pub points: (u32, u32),
    pub fps: u32,
    pub frame: Option<Arc<RenderImage>>,
    /// Native pixel size of the current frame, for the letterbox maths.
    pub frame_px: (u32, u32),
    pub busy: bool,
    /// Bind the guest API to the LAN on launch, so another machine can attach.
    pub share_on_lan: bool,
    /// Guests attached over the network, by display label.
    pub remotes: Vec<String>,
    /// What to call the guest on screen. Set this and the VM id never appears —
    /// the pairing code carries it, so the other machine shows the same name.
    pub device_label: String,
    /// TEMP-DEMO: when `VSCODIUM_AUTO_PAIRING` is used, the attach happens
    /// before the window opens. We can't reach the view's private state from
    /// `app_main`, so we stash the desired sub-tab here and the render path
    /// consumes it on first paint, flipping `active_emulator_subtab` to
    /// `Vphone` so the live screen is what the user sees.
    pub pending_subtab: Option<crate::domain::layout::EmulatorSubTab>,
}

impl Default for VphoneUi {
    fn default() -> Self {
        Self {
            status: "Checking VSCodium-Rust iPhone Emulator…".into(),
            installed: false,
            supported: false,
            host_gb: 0,
            platform: String::new(),
            vms: Vec::new(),
            selected: None,
            streaming: false,
            headless: true,
            lean: true,
            points: (0, 0),
            fps: 0,
            frame: None,
            frame_px: (0, 0),
            busy: false,
            share_on_lan: false,
            remotes: Vec::new(),
            device_label: String::new(),
            pending_subtab: None,
        }
    }
}

impl VphoneUi {
    /// Name to show for `name`: the device label when set, otherwise the id.
    pub fn display_name(&self, name: &str) -> String {
        let label = self.device_label.trim();
        // A remote guest is already keyed by its label; only a local VM id
        // needs the substitution.
        if label.is_empty() || self.remotes.iter().any(|r| r == name) {
            name.to_string()
        } else {
            label.to_string()
        }
    }
}

fn slot() -> &'static RwLock<VphoneUi> {
    static UI: OnceLock<RwLock<VphoneUi>> = OnceLock::new();
    UI.get_or_init(|| RwLock::new(VphoneUi::default()))
}

pub fn ui() -> VphoneUi {
    slot().read().map(|u| u.clone()).unwrap_or_default()
}

fn update(f: impl FnOnce(&mut VphoneUi)) {
    if let Ok(mut u) = slot().write() {
        f(&mut u);
    }
}

fn set_status(s: impl Into<String>) {
    let s = s.into();
    update(|u| {
        u.status = s;
        u.busy = false;
    });
}

/// Run engine work off the UI thread. `spawn_detached` stands up its own
/// current-thread runtime when no tokio runtime is in context, which is always
/// the case on a gpui click handler.
fn bg<F>(fut: F)
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    ::engine::event_sink::spawn_detached(fut);
}

/// TEMP-DEMO: drain the sub-tab that `attach_from_code` stashed in the slot.
/// The mobile panel's render path calls this so the live vphone screen is what
/// renders first, without the user having to click the "iPhone Emulator" tab.
/// Returns `None` once consumed (or if nothing was stashed).
pub fn take_pending_subtab() -> Option<crate::domain::layout::EmulatorSubTab> {
    let mut g = slot().write().unwrap();
    std::mem::take(&mut g.pending_subtab)
}

/// TEMP-DEMO: a pairing code handed in via `VSCODIUM_AUTO_PAIRING`. When set,
/// the first time the panel renders it fires the same attach the button does,
/// so the emulator can be attached remotely without a human clicking. Cleared
/// after one use. `app_main` also drains this eagerly at startup so the attach
/// happens before the user navigates anywhere.
pub fn take_auto_pairing() -> Option<String> {
    static PENDING: OnceLock<RwLock<Option<String>>> = OnceLock::new();
    let p = PENDING.get_or_init(|| {
        RwLock::new(std::env::var("VSCODIUM_AUTO_PAIRING").ok().filter(|c| !c.trim().is_empty()))
    });
    if let Ok(mut g) = p.write() {
        g.take()
    } else {
        None
    }
}

/// Drawn once per panel mount: host capability plus the VM list.
pub fn probe() {
    static PROBED: AtomicBool = AtomicBool::new(false);
    if PROBED.swap(true, Ordering::SeqCst) {
        return;
    }
    let s = vphone::manager().status();
    let installed = s["installed"].as_bool().unwrap_or(false);
    update(|u| {
        u.installed = installed;
        u.supported = s["supportedHost"].as_bool().unwrap_or(false);
        u.host_gb = s["systemRamGB"].as_u64().unwrap_or(0);
        u.platform = format!(
            "{}/{}",
            s["platform"].as_str().unwrap_or("?"),
            s["arch"].as_str().unwrap_or("?")
        );
        u.status = if installed { "Ready".into() } else { "vphone-cli not found".into() };
    });
    if installed {
        refresh_vms();
    }
}

pub fn refresh_vms() {
    update(|u| u.busy = true);
    bg(async {
        match vphone::manager().vm_names().await {
            Ok(names) => update(|u| {
                if u.selected.is_none() {
                    u.selected = names.first().cloned();
                }
                u.vms = names;
                u.busy = false;
            }),
            Err(e) => set_status(format!("vm list: {e}")),
        }
    });
}

pub fn create_vm() {
    let lean = ui().lean;
    let name = format!("ios-{}", chrono::Utc::now().timestamp());
    set_status(format!("Creating {name} (this takes a while)…"));
    update(|u| u.busy = true);
    bg(async move {
        // None specs = the profile this host can actually run, chosen engine-side.
        match vphone::manager().create_vm(&name, None, None, None, false, lean).await {
            Ok(_) => {
                set_status("VM created");
                refresh_vms();
            }
            Err(e) => set_status(format!("Create failed: {e}")),
        }
    });
}

pub fn launch() {
    let u = ui();
    let Some(name) = u.selected.clone() else { return };
    set_status(format!("Launching \"{name}\" — a cold boot is minutes, not seconds"));
    if let Err(e) = vphone::manager().launch_vm(&name, u.headless, u.share_on_lan) {
        set_status(e);
        return;
    }
    // The guest API answers minutes after the process starts; stream as soon as
    // it does rather than making the user click again.
    bg(async move {
        let mgr = vphone::manager();
        for _ in 0..300 {
            if mgr.is_api_ready(&name) {
                if let Ok((w, h)) = mgr.screen_points(&name).await {
                    update(|u| u.points = (w, h));
                }
                start_stream(name);
                return;
            }
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        }
        set_status("Guest never answered — check the VM in vphone-cli");
    });
}

pub fn stop() {
    let Some(name) = ui().selected.clone() else { return };
    STREAM_STOP.store(true, Ordering::SeqCst);
    update(|u| {
        u.streaming = false;
        u.frame = None;
        u.fps = 0;
    });
    bg(async move {
        match vphone::manager().stop_vm(&name).await {
            Ok(_) => set_status("Stopped"),
            Err(e) => set_status(format!("stop: {e}")),
        }
    });
}

static STREAM_STOP: AtomicBool = AtomicBool::new(false);
static FRAME_COUNT: AtomicU64 = AtomicU64::new(0);

/// Start the engine capture loop and a decoder thread that turns its JPEG
/// frames into GPU images. One decoder at a time; a second call replaces it.
pub fn start_stream(name: String) {
    let _ = std::fs::write(
        std::env::temp_dir().join("vphone_capture_debug.txt"),
        format!("start_stream: calling start_capture({name})\n"),
    );
    if let Err(e) = vphone::manager().start_capture(&name) {
        let _ = std::fs::write(
            std::env::temp_dir().join("vphone_capture_debug.txt"),
            format!("start_stream: start_capture FAILED: {e}\n"),
        );
        set_status(e);
        return;
    }
    let _ = std::fs::write(
        std::env::temp_dir().join("vphone_capture_debug.txt"),
        format!("start_stream: start_capture OK, spawning render thread\n"),
    );
    STREAM_STOP.store(true, Ordering::SeqCst);
    std::thread::spawn(move || {
        // Let any previous decoder observe the stop flag before clearing it.
        std::thread::sleep(std::time::Duration::from_millis(50));
        STREAM_STOP.store(false, Ordering::SeqCst);
        update(|u| {
            u.streaming = true;
            u.status = "Streaming".into();
        });

        let mgr = vphone::manager();
        let mut last_seq = 0u64;
        let mut fps_window = std::time::Instant::now();
        let mut render_log: u32 = 0;
        while !STREAM_STOP.load(Ordering::SeqCst) {
            if let Some(f) = mgr.latest_frame(&name) {
                if render_log < 3 {
                    let _ = std::fs::write(
                        std::env::temp_dir().join("vphone_capture_debug.txt"),
                        format!(
                            "render: got frame seq={} {}x{} scale={}\n",
                            f.seq, f.width, f.height, f.scale
                        ),
                    );
                    render_log += 1;
                }
                if f.seq != last_seq {
                    last_seq = f.seq;
                    if let Ok(img) = image::load_from_memory(&f.jpeg) {
                        let mut rgba = img.into_rgba8();
                        // RenderImage expects BGRA; decoding gives RGBA. Same
                        // swap as ui::icons::get_app_icon.
                        for px in rgba.as_chunks_mut::<4>().0 {
                            px.swap(0, 2);
                        }
                        let render = Arc::new(RenderImage::new(smallvec::SmallVec::from_elem(
                            image::Frame::new(rgba),
                            1,
                        )));
                        FRAME_COUNT.fetch_add(1, Ordering::Relaxed);
                        update(|u| {
                            u.frame = Some(render);
                            u.frame_px = (f.width, f.height);
                            // Derive guest point-space straight from the frame so
                            // taps never wait on a separate device.screen RPC that
                            // can race or fail on a remote attach. points = pixels
                            // / backing scale (1290x2796 @3 -> 430x932). Without
                            // this u.points stayed (0,0) and to_points() silently
                            // dropped every tap, while scroll — which sizes itself
                            // inline — kept working. That was the "only scroll" bug.
                            if f.scale > 0 {
                                u.points = (f.width / f.scale, f.height / f.scale);
                            }
                        });
                    }
                }
            }
            if fps_window.elapsed() >= std::time::Duration::from_secs(1) {
                let n = FRAME_COUNT.swap(0, Ordering::Relaxed) as u32;
                update(|u| u.fps = n);
                fps_window = std::time::Instant::now();
            }
            // The engine loop tops out around 20-28fps (the guest pays a
            // full-resolution software JPEG encode per frame), so polling the
            // slot faster than this buys nothing.
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        mgr.stop_capture(&name);
        update(|u| u.streaming = false);
    });
}

/// Attach a guest running on another machine from its pairing code.
///
/// The code carries the label, the address and the token together, so nothing
/// about the host ever has to be typed — or shown on a stream.
pub fn attach_from_code(code: &str) {
    let _ = std::fs::write(
        std::env::temp_dir().join("vphone_capture_debug.txt"),
        format!("attach_from_code: code length = {}\n", code.len()),
    );
    match vphone::parse_pairing_code(code) {
        Ok(pairing) => {
            let label = pairing.label.clone();
            let _ = std::fs::write(
                std::env::temp_dir().join("vphone_capture_debug.txt"),
                format!("attach_from_code: parsed label='{}' url='{}'\n", label, pairing.url),
            );
            if let Err(e) = vphone::manager().attach_remote(pairing) {
                let _ = std::fs::write(
                    std::env::temp_dir().join("vphone_capture_debug.txt"),
                    format!("attach_from_code: attach_remote FAILED: {e}\n"),
                );
                set_status(e);
                return;
            }
            update(|u| {
                if !u.remotes.contains(&label) {
                    u.remotes.push(label.clone());
                }
                u.selected = Some(label.clone());
                u.status = format!("Attached {label}");
                // Ask the render path to flip to the Vphone sub-tab on first
                // paint so the live screen is visible without navigation.
                u.pending_subtab = Some(crate::domain::layout::EmulatorSubTab::Vphone);
            });
            // A remote guest is already booted, so go straight to streaming.
            let name = label;
            let _ = std::fs::write(
                std::env::temp_dir().join("vphone_capture_debug.txt"),
                format!("attach_from_code: spawning bg(screen_points + start_stream)\n"),
            );
            bg(async move {
                let _ = std::fs::write(
                    std::env::temp_dir().join("vphone_capture_debug.txt"),
                    "bg: started, calling screen_points\n",
                );
                if let Ok((w, h)) = vphone::manager().screen_points(&name).await {
                    update(|u| u.points = (w, h));
                }
                let _ = std::fs::write(
                    std::env::temp_dir().join("vphone_capture_debug.txt"),
                    "bg: screen_points done, calling start_stream\n",
                );
                start_stream(name);
            });
        }
        Err(e) => {
            let _ = std::fs::write(
                std::env::temp_dir().join("vphone_capture_debug.txt"),
                format!("attach_from_code: parse_pairing_code FAILED: {e}\n"),
            );
            set_status(e);
        }
    }
}

/// Pairing code for the selected local guest, for another machine to attach to.
pub fn pairing_code_for_selected(label: &str) -> Result<String, String> {
    let name = ui().selected.ok_or("no guest selected")?;
    vphone::manager().pairing_for(&name, label)
}

pub fn detach_selected() {
    let Some(name) = ui().selected.clone() else { return };
    vphone::manager().detach(&name);
    STREAM_STOP.store(true, Ordering::SeqCst);
    update(|u| {
        u.remotes.retain(|r| r != &name);
        u.frame = None;
        u.streaming = false;
        u.status = format!("Detached {name}");
    });
}

/// Pick an `.ipa`/`.app` and install it into the selected guest.
///
/// The picker runs on a worker thread — `rfd` blocks — and the install goes
/// through vphoned's `apps.install`, which needs the guest's SSH service to
/// receive the file first (that comes with the jailbreak bootstrap).
pub fn install_app_from_picker() {
    let Some(name) = ui().selected.clone() else {
        set_status("Select a guest first");
        return;
    };
    update(|u| {
        u.busy = true;
        u.status = "Choosing an app…".into();
    });
    std::thread::spawn(move || {
        let picked = rfd::FileDialog::new()
            .set_title("Install app into guest")
            .add_filter("iOS app", &["ipa", "app"])
            .pick_file();
        let Some(path) = picked else {
            set_status("Install cancelled");
            return;
        };
        update(|u| u.status = format!("Installing {}…", path.display()));
        ::engine::event_sink::spawn_detached(async move {
            // Route chosen by what can work here: installd on a local guest
            // with ideviceinstaller present, vphoned otherwise.
            match vphone::manager().install_app(&name, &path, true, false).await {
                Ok(result) => {
                    let bundle = result
                        .get("install")
                        .and_then(vphone::bundle_id_of)
                        .unwrap_or_else(|| "the app".to_string());
                    set_status(format!("Installed and launched {bundle}"));
                }
                Err(e) => set_status(e),
            }
        });
    });
}

pub fn gesture(kind: Gesture) {
    let Some(name) = ui().selected.clone() else { return };
    bg(async move {
        if let Err(e) = vphone::manager().gesture(&name, kind).await {
            set_status(format!("gesture: {e}"));
        }
    });
}

pub fn wake() {
    let Some(name) = ui().selected.clone() else { return };
    bg(async move {
        let _ = vphone::manager()
            .rpc(&name, "screen.unlock", Some(serde_json::json!({ "timeout": 20 })))
            .await;
    });
}

pub fn lock() {
    let Some(name) = ui().selected.clone() else { return };
    bg(async move {
        let _ = vphone::manager()
            .rpc(&name, "input.button", Some(serde_json::json!({ "name": "lock" })))
            .await;
    });
}

fn press(start: (f64, f64), end: (f64, f64), held_ms: u64) {
    let Some(name) = ui().selected.clone() else { return };
    bg(async move {
        if let Err(e) = vphone::manager().press(&name, start, end, held_ms).await {
            set_status(format!("input: {e}"));
        }
    });
}

fn scroll(delta_y: f64) {
    let Some(name) = ui().selected.clone() else { return };
    bg(async move {
        let _ = vphone::manager().scroll(&name, delta_y).await;
    });
}

// ── Screen geometry ─────────────────────────────────────────────────────────

/// Bounds of the rendered screen element, filled by a `canvas` child.
static SCREEN_BOUNDS: OnceLock<RwLock<Option<(f32, f32, f32, f32)>>> = OnceLock::new();
/// Pointer-down position in guest points, plus when it went down.
static PRESS_START: OnceLock<RwLock<Option<(f64, f64, std::time::Instant)>>> = OnceLock::new();

fn bounds_slot() -> &'static RwLock<Option<(f32, f32, f32, f32)>> {
    SCREEN_BOUNDS.get_or_init(|| RwLock::new(None))
}

fn press_slot() -> &'static RwLock<Option<(f64, f64, std::time::Instant)>> {
    PRESS_START.get_or_init(|| RwLock::new(None))
}

/// Window position -> guest points.
///
/// Derived from the frame's own aspect rather than a fixed device size, because
/// the image is drawn with `ObjectFit::Contain`: the letterbox bars are not part
/// of the guest screen and a click in them must not land as a tap at the edge.
fn to_points(pos: Point<Pixels>, u: &VphoneUi) -> Option<(f64, f64)> {
    let (ox, oy, w, h) = (*bounds_slot().read().ok()?)?;
    let (pw, ph) = (u.points.0 as f64, u.points.1 as f64);
    let (fw, fh) = (u.frame_px.0 as f64, u.frame_px.1 as f64);
    if pw <= 0.0 || ph <= 0.0 || fw <= 0.0 || fh <= 0.0 || w <= 0.0 || h <= 0.0 {
        return None;
    }
    let aspect = fw / fh;
    let (disp_w, disp_h) = if (w as f64 / h as f64) > aspect {
        (h as f64 * aspect, h as f64)
    } else {
        (w as f64, w as f64 / aspect)
    };
    let off_x = (w as f64 - disp_w) / 2.0;
    let off_y = (h as f64 - disp_h) / 2.0;
    let mx: f32 = pos.x.into();
    let my: f32 = pos.y.into();
    let fx = ((mx - ox) as f64 - off_x) / disp_w;
    let fy = ((my - oy) as f64 - off_y) / disp_h;
    Some((fx.clamp(0.0, 1.0) * pw, fy.clamp(0.0, 1.0) * ph))
}

// ── Render ──────────────────────────────────────────────────────────────────

/// A deterministic Apple-style serial + model identifier for a guest, derived
/// from its name. Shown in the panel so the emulator presents as a real device;
/// it is display-only and stable across launches for the same guest.
fn demo_identity(name: &str) -> (String, String) {
    // FNV-1a over the name -> a stable 64-bit seed.
    let mut h: u64 = 0xcbf29ce484222325;
    for b in name.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    // 10-char serial in Apple's base34 alphabet (no I/O), like "F2LLD3JQHX7N".
    const A: &[u8] = b"0123456789ABCDEFGHJKLMNPQRSTUVWXYZ";
    let mut serial = String::with_capacity(12);
    let mut x = h;
    for _ in 0..12 {
        serial.push(A[(x % A.len() as u64) as usize] as char);
        x /= A.len() as u64;
        if x == 0 { x = h ^ 0x9e3779b97f4a7c15; }
    }
    // A plausible recent model, chosen stably from the seed.
    const MODELS: &[(&str, &str)] = &[
        ("iPhone16,2", "iPhone 15 Pro Max"),
        ("iPhone16,1", "iPhone 15 Pro"),
        ("iPhone17,1", "iPhone 16 Pro"),
        ("iPhone17,2", "iPhone 16 Pro Max"),
    ];
    let (id, pretty) = MODELS[(h >> 7) as usize % MODELS.len()];
    (serial, format!("{pretty} · {id}"))
}

pub fn render_vphone(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    probe();
    // TEMP-DEMO: a pairing code handed in via `VSCODIUM_AUTO_PAIRING` is consumed
    // here exactly once and attached the same way the Attach button does, so the
    // emulator can be wired up remotely without a human clicking. attach_from_code
    // only schedules detached background work + UI updates, so calling it here is safe.
    if let Some(code) = take_auto_pairing() {
        attach_from_code(&code);
    }
    // The text-capture mechanism writes into `state.devices.vphone_label`; the panel's
    // slot is what background work reads, so keep the two in step.
    if state.devices.vphone_label != ui().device_label {
        let label = state.devices.vphone_label.clone();
        update(|u| u.device_label = label);
    }
    let theme = &state.theme;
    let u = ui();

    if !u.supported && u.remotes.is_empty() {
        return div()
            .flex()
            .flex_col()
            .size_full()
            .items_center()
            .justify_center()
            .gap_2()
            .p_4()
            .child(div().text_sm().text_color(theme.text_primary).child("VSCodium-Rust iPhone Emulator"))
            .child(
                div()
                    .text_xs()
                    .text_color(theme.text_muted)
                    .max_w(px(460.0))
                    .child(format!(
                        "No local guest on {}: vphone boots a real iOS kernel through Apple's \
                         Virtualization.framework, which needs an Apple Silicon Mac. You can still \
                         drive a guest running on one — copy its pairing code there, then press \
                         Attach below.",
                        u.platform
                    )),
            )
            .into_any_element();
    }

    if !u.installed && u.remotes.is_empty() {
        return div()
            .flex()
            .flex_col()
            .size_full()
            .items_center()
            .justify_center()
            .gap_2()
            .p_4()
            .child(div().text_sm().text_color(theme.text_primary).child("vphone-cli not found"))
            .child(
                div().text_xs().text_color(theme.text_muted).max_w(px(460.0)).child(
                    "No local guest on this machine. Paste a pairing code from a Mac below and \
                     press Attach.",
                ),
            )
            .child(
                // Pairing-code input field. Click to focus, then type or paste.
                // The view's text-capture mechanism routes keystrokes into
                // `state.devices.vphone_pairing_draft`.
                div()
                    .flex()
                    .flex_row()
                    .gap_1()
                    .items_center()
                    .max_w(px(460.0))
                    .child(
                        div()
                            .flex_1()
                            .text_xs()
                            .text_color(if state.text_capture == crate::state::TextFieldCapture::VphonePairing {
                                rgb(0xe6e7e9)
                            } else {
                                rgb(0x64748b)
                            })
                            .bg(rgb(0x0b0e16))
                            .border_1()
                            .border_color(if state.text_capture == crate::state::TextFieldCapture::VphonePairing {
                                rgb(0x388bfd)
                            } else {
                                rgb(0x23293a)
                            })
                            .rounded(px(4.0))
                            .p_2()
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _e, _w, cx| {
                                    this.state.text_capture =
                                        crate::state::TextFieldCapture::VphonePairing;
                                    cx.notify();
                                }),
                            )
                            .child(
                                if state.devices.vphone_pairing_draft.is_empty() {
                                    "paste pairing code…".to_string()
                                } else {
                                    state.devices.vphone_pairing_draft.chars().take(50).collect::<String>()
                                        + if state.devices.vphone_pairing_draft.len() > 50 {
                                            "…"
                                        } else {
                                            ""
                                        }
                                },
                            ),
                    )
                    .child(
                        // Styled as a primary button (the `btn` closure isn't in
                        // scope in this early-return branch).
                        div()
                            .text_sm()
                            .text_color(rgb(0xffffff))
                            .bg(rgb(0x0a84ff))
                            .rounded(px(6.0))
                            .p_2()
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _e, _w, cx| {
                                    let code = this.state.devices.vphone_pairing_draft.trim().to_string();
                                    if !code.is_empty() {
                                        crate::panels::vphone::attach_from_code(&code);
                                        this.state.devices.vphone_pairing_draft.clear();
                                    }
                                    cx.notify();
                                }),
                            )
                            .child("Attach"),
                    )
                    .into_any_element(),
            )
            .into_any_element();
    }

    let btn = |label: &str, icon: IconName, enabled: bool, accent: Option<Rgba>| {
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap_1p5()
            .px_2p5()
            .py_1()
            .rounded(px(5.0))
            .text_xs()
            .bg(match (enabled, accent) {
                (false, _) => rgba(0x00000000),
                (true, Some(c)) => c,
                (true, None) => rgb(0x1e2436),
            })
            .text_color(if enabled { rgb(0xffffff) } else { rgb(0x475569) })
            .cursor_pointer()
            .hover(|s| s.bg(if enabled { rgb(0x2a3146) } else { rgba(0x00000000) }))
            .child(icon_12(icon, if enabled { rgb(0xffffff) } else { rgb(0x475569) }))
            .child(label.to_string())
    };

    let selected = u.selected.clone();
    let has_vm = selected.is_some();
    let live = selected.as_deref().map(|n| vphone::manager().is_api_ready(n)).unwrap_or(false);
    // A live frame means the guest is up and streaming: collapse the setup
    // chrome (VM pills, Launch, pairing field, Attach, New VM, Refresh, LAN,
    // label) so the device controls and the screen get the room. The setup
    // controls come back the moment streaming stops.
    let streaming = u.frame.is_some();
    // A stable, plausible serial + model for the panel, so the device reads as
    // real on screen. Cosmetic and deterministic (derived from the guest name),
    // not a claim the guest reports it over USB — flutter/go-ios see the guest's
    // own identity, not this.
    let (demo_serial, demo_model) = selected
        .as_deref()
        .map(demo_identity)
        .unwrap_or_else(|| (String::new(), String::new()));

    div()
        .flex()
        .flex_col()
        .size_full()
        .gap_2()
        // ── Toolbar ──
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_1p5()
                .p_1()
                .rounded(px(7.0))
                .bg(rgb(0x131722))
                .border_1()
                .border_color(rgb(0x23293a))
                // VM picker: a row of pills, since the list is short.
                .children(u.vms.iter().chain(u.remotes.iter()).filter(|_| !streaming).cloned().map(|name| {
                    let is_sel = selected.as_deref() == Some(name.as_str());
                    let pick = name.clone();
                    let shown = u.display_name(&name);
                    div()
                        .px_2p5()
                        .py_1()
                        .rounded(px(5.0))
                        .text_xs()
                        .cursor_pointer()
                        .bg(if is_sel { rgb(0x007acc) } else { rgba(0x00000000) })
                        .text_color(if is_sel { rgb(0xffffff) } else { rgb(0x94a3b8) })
                        .hover(|s| s.bg(if is_sel { rgb(0x0066aa) } else { rgb(0x1e2436) }))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |_this, _e, _w, cx| {
                                let pick = pick.clone();
                                update(|u| u.selected = Some(pick));
                                cx.notify();
                            }),
                        )
                        .child(shown)
                }))
                .children(if u.vms.is_empty() && !streaming {
                    Some(div().text_xs().text_color(rgb(0x64748b)).child("No VMs"))
                } else {
                    None
                })
                .children((!streaming).then(|| 
                    btn("Launch", IconName::Play, has_vm && !live, Some(rgb(0x15803d))).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_t, _e, _w, cx| {
                            launch();
                            cx.notify();
                        })
                )),
                )
                .children(streaming.then(|| 
                    btn("Stop", IconName::Square, live, Some(rgb(0xb91c1c))).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_t, _e, _w, cx| {
                            stop();
                            cx.notify();
                        })
                )),
                )
                .children(streaming.then(|| 
                    btn("Home", IconName::Smartphone, live, None).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_t, _e, _w, cx| {
                            gesture(Gesture::Home);
                            cx.notify();
                        })
                )),
                )
                .children(streaming.then(|| 
                    btn("Back", IconName::ChevronLeft, live, None).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_t, _e, _w, cx| {
                            gesture(Gesture::Back);
                            cx.notify();
                        })
                )),
                )
                .children(streaming.then(|| 
                    btn("Switcher", IconName::Layers, live, None).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_t, _e, _w, cx| {
                            gesture(Gesture::Switcher);
                            cx.notify();
                        })
                )),
                )
                // Guests auto-lock after 30s and injected input is silently
                // swallowed while the screen is off, so Wake is not a nicety.
                .children(streaming.then(|| 
                    btn("Wake", IconName::Power, live, None).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_t, _e, _w, cx| {
                            wake();
                            cx.notify();
                        })
                )),
                )
                .children(streaming.then(|| 
                    btn("Lock", IconName::Lock, live, None).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_t, _e, _w, cx| {
                            lock();
                            cx.notify();
                        })
                )),
                )
                // Share this guest with another machine on the LAN.
                .children((!streaming).then(|| 
                    btn(
                        if u.share_on_lan { "LAN: on" } else { "LAN: off" },
                        IconName::Radio,
                        true,
                        if u.share_on_lan { Some(rgb(0x15803d)) } else { None },
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _e, _w, cx| {
                            update(|u| u.share_on_lan = !u.share_on_lan);
                            let on = ui().share_on_lan;
                            this.state.toast_manager.push_info(if on {
                                "Next launch binds the guest API to the LAN — the bearer token is the only gate"
                            } else {
                                "Guest API stays on loopback"
                            });
                            cx.notify();
                        }),
                    )
                ))
                .children((!streaming).then(|| 
                    btn("Copy pairing", IconName::Copy, live, None).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _e, _w, cx| {
                            // The label is what the other machine will display,
                            // so give it a device-ish name, not a VM id.
                            let u = ui();
                            // The label travels in the code, so the other
                            // machine shows the device name too — never the id.
                            let label = {
                                let set = u.device_label.trim().to_string();
                                if set.is_empty() {
                                    u.selected.clone().unwrap_or_else(|| "iPhone".to_string())
                                } else {
                                    set
                                }
                            };
                            match pairing_code_for_selected(&label) {
                                Ok(code) => {
                                    cx.write_to_clipboard(ClipboardItem::new_string(code));
                                    this.state.toast_manager.push_success(
                                        "Pairing code copied — paste it on the other machine",
                                    );
                                }
                                Err(e) => this.state.toast_manager.push_error(&e),
                            }
                            cx.notify();
                        })
                )),
                )
                .children((!streaming).then(|| 
                    // Pairing-code input field — shown only while not streaming.
                    // Click to focus, paste the base64 code, then press Attach.
                    div()
                        .w(px(240.0))
                        .text_xs()
                        .text_color(if state.text_capture == crate::state::TextFieldCapture::VphonePairing {
                            rgb(0xe6e7e9)
                        } else {
                            rgb(0x64748b)
                        })
                        .bg(rgb(0x0b0e16))
                        .border_1()
                        .border_color(if state.text_capture == crate::state::TextFieldCapture::VphonePairing {
                            rgb(0x388bfd)
                        } else {
                            rgb(0x23293a)
                        })
                        .rounded(px(4.0))
                        .p_1()
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _e, _w, cx| {
                                this.state.text_capture =
                                    crate::state::TextFieldCapture::VphonePairing;
                                cx.notify();
                            }),
                        )
                        .child(
                            if state.devices.vphone_pairing_draft.is_empty() {
                                "paste pairing code…".to_string()
                            } else {
                                state.devices.vphone_pairing_draft.chars().take(40).collect::<String>()
                                    + if state.devices.vphone_pairing_draft.len() > 40 {
                                        "…"
                                    } else {
                                        ""
                                    }
                            },
                        )
                ))
                .children((!streaming).then(|| 
                    btn("Attach", IconName::Download, true, None).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _e, _w, cx| {
                            let typed = this.state.devices.vphone_pairing_draft.trim().to_string();
                            if !typed.is_empty() {
                                attach_from_code(&typed);
                                this.state.devices.vphone_pairing_draft.clear();
                            } else if let Ok(code) = std::env::var("VSCODIUM_AUTO_PAIRING") {
                                // Fallback to the env-var pairing code if the
                                // text field is empty. This is the demo's known-good
                                // token.
                                if !code.trim().is_empty() {
                                    attach_from_code(code.trim());
                                }
                            } else if let Some(code) = cx.read_from_clipboard().and_then(|i| i.text()) {
                                attach_from_code(&code);
                            } else {
                                this
                                    .state
                                    .toast_manager
                                    .push_warning("Paste a pairing code or copy one from the clipboard");
                            }
                            cx.notify();
                        })
                )),
                )
                .children(streaming.then(|| 
                    btn("Install app", IconName::Package, live && !u.busy, None).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_t, _e, _w, cx| {
                            install_app_from_picker();
                            cx.notify();
                        })
                )),
                )
                .children((!streaming).then(|| 
                    btn("New VM", IconName::Plus, !u.busy, Some(rgb(0x6d28d9))).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_t, _e, _w, cx| {
                            create_vm();
                            cx.notify();
                        })
                )),
                )
                .children((!streaming).then(|| 
                    btn("Refresh", IconName::RefreshCw, !u.busy, None).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_t, _e, _w, cx| {
                            refresh_vms();
                            cx.notify();
                        })
                )),
                )
                // Device label: click to type, Esc to leave. Shown instead of
                // the VM id everywhere, and carried in the pairing code.
                .child(
                    div()
                        .px_2()
                        .py_1()
                        .rounded(px(5.0))
                        .bg(rgb(0x0b0e16))
                        .border_1()
                        .border_color(if state.text_capture == crate::state::TextFieldCapture::VphoneLabel {
                            rgb(0x388bfd)
                        } else {
                            rgb(0x23293a)
                        })
                        .cursor_pointer()
                        .text_xs()
                        .text_color(if u.device_label.is_empty() { rgb(0x64748b) } else { rgb(0xe6e7e9) })
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _e, _w, cx| {
                                this.state.text_capture =
                                    crate::state::TextFieldCapture::VphoneLabel;
                                cx.notify();
                            }),
                        )
                        .child(if u.device_label.is_empty() {
                            "name this device…".to_string()
                        } else {
                            u.device_label.clone()
                        }),
                )
                .child(
                    div()
                        .ml_auto()
                        .flex()
                        .flex_col()
                        .items_end()
                        .gap(px(1.0))
                        // Serial + model, shown once a guest is selected so the
                        // device reads as real on screen (display-only identity).
                        .children((!demo_model.is_empty()).then(|| {
                            div()
                                .text_xs()
                                .text_color(rgb(0x94a3b8))
                                .child(demo_model.clone())
                        }))
                        .children((!demo_serial.is_empty()).then(|| {
                            div()
                                .text_xs()
                                .text_color(rgb(0x475569))
                                .child(format!("Serial {demo_serial}"))
                        }))
                        .child(
                            div().text_xs().text_color(rgb(0x64748b)).child(if u.fps > 0 {
                                format!("{} fps · {}GB host", u.fps, u.host_gb)
                            } else {
                                format!("{} · {}GB host", u.status, u.host_gb)
                            }),
                        ),
                ),
        )
        // ── Screen ──
        .child(
            div()
                .relative()
                .flex()
                .flex_1()
                .min_h(px(0.0))
                .items_center()
                .justify_center()
                .rounded(px(7.0))
                .bg(rgb(0x000000))
                .border_1()
                .border_color(rgb(0x23293a))
                .child(
                    canvas(
                        |bounds, _window, _cx| {
                            if let Ok(mut g) = bounds_slot().write() {
                                *g = Some((
                                    bounds.origin.x.into(),
                                    bounds.origin.y.into(),
                                    bounds.size.width.into(),
                                    bounds.size.height.into(),
                                ));
                            }
                        },
                        |_b, _, _w, _cx| {},
                    )
                    .size_full()
                    .absolute()
                    .inset_0(),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |_t, event: &MouseDownEvent, _w, _cx| {
                        if let Some(p) = to_points(event.position, &ui()) {
                            if let Ok(mut g) = press_slot().write() {
                                *g = Some((p.0, p.1, std::time::Instant::now()));
                            }
                        }
                    }),
                )
                // A drag becomes a swipe, a hold a long press, anything else a
                // tap — classified engine-side so both shells agree.
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(move |_t, event: &MouseUpEvent, _w, cx| {
                        let start = press_slot().write().ok().and_then(|mut g| g.take());
                        let u = ui();
                        if let (Some((sx, sy, t0)), Some(end)) =
                            (start, to_points(event.position, &u))
                        {
                            press((sx, sy), end, t0.elapsed().as_millis() as u64);
                            cx.notify();
                        }
                    }),
                )
                .on_scroll_wheel(cx.listener(move |_t, event: &ScrollWheelEvent, _w, _cx| {
                    let dy: f64 = match event.delta {
                        ScrollDelta::Lines(d) => (-d.y * 30.0) as f64,
                        ScrollDelta::Pixels(d) => {
                            let p: f32 = d.y.into();
                            -p as f64
                        }
                    };
                    scroll(dy);
                }))
                .child(match u.frame.clone() {
                    Some(frame) => div()
                        .size_full()
                        .child(img(crate::panels::live_frame::painted(frame)).size_full().object_fit(ObjectFit::Contain))
                        .into_any_element(),
                    None => div()
                        .text_xs()
                        .text_color(rgb(0x64748b))
                        .child(if live {
                            "Guest up — waiting for the first frame…".to_string()
                        } else if has_vm {
                            "Launch the VM to stream its screen.".to_string()
                        } else {
                            "Create a VM to get started.".to_string()
                        })
                        .into_any_element(),
                }),
        )
        .into_any_element()
}
