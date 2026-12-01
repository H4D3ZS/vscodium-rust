//! Pure-Rust CoreDevice screen mirror — shell-agnostic core.
//!
//! Resolves a device by UDID over usbmux, brings up the `idevice` crate's
//! RSD/CoreDevice tunnel, starts a `DisplayService` media-stream session, and
//! pipes the resulting Annex-B HEVC into a hardware-accelerated `mpv` for
//! interactive, near-zero-latency playback.
//!
//! This mirrors the approach of `omarchy-iphone-mirror` (Python +
//! `pymobiledevice3`) but the transport itself — usbmux → RSD tunnel →
//! DisplayService XPC → RTP/HEVC depacketization — is the `idevice` crate's
//! own pure-Rust implementation (MIT, <https://github.com/jkcoxson/idevice>),
//! not a hand port. This module is the glue: device resolution, the
//! audio-then-video negotiation sequence Device Hub uses, and the receive →
//! decode pipeline.
//!
//! No `tauri` dependency anywhere in this file — it's compiled into both the
//! Tauri shell (`default-features = false` is NOT set for `src-tauri` there,
//! so this plus [`super::mirror`]'s thin wrapper both build) and the gpui
//! shell (`src-native`, which depends on `src-tauri` with
//! `default-features = false` — only this file builds; [`super::mirror`]
//! does not). Progress/log lines go through the caller-supplied [`LogSink`]
//! instead of a Tauri event emit, so each shell can route them to its own
//! UI (a Tauri event for the WebView, a gpui `Model` update for the native
//! shell) without this file knowing which.
//!
//! # Input
//! Tap/swipe ride `idevice::core_device::hid::UniversalHidServiceClient`,
//! opened on the same RSD tunnel right after the media stream starts — per
//! that module's own docs, the device drops synthetic HID events entirely
//! unless a displayservice stream is active, so input literally cannot work
//! without the mirror already running. Typed text still goes through the
//! existing WDA-based `iphone_wda_type` in [`super::super::iphone_control`]
//! (Tauri shell only, `#[cfg(feature = "tauri")]`): CoreDevice's text path is
//! the raw `mainKeyboard` HID surface (one HID keyboard-usage report per
//! keystroke, shift state tracked manually) and WDA's `/wda/keys` already
//! does this correctly — not worth re-deriving.
//!
//! Clicking directly on the mirrored video rides mpv's own JSON IPC
//! (`--input-ipc-server`): an `input.conf` binds `MBTN_LEFT`/`MBTN_LEFT-up` to
//! `script-message`, which mpv's own `mouse-pos` property (normalized to OSD
//! pixel space) plus the known native video resolution (from the HEVC SPS we
//! already parse to size the window) scale into device pixel coordinates —
//! see [`run_mouse_bridge`]. Confirmed against mpv's own documented JSON IPC
//! protocol, not guessed.

use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use idevice::{
    IdeviceService, RsdService,
    core_device::{
        CallInfoBlob, HevcDepacketizer, RtpPacket, UniversalHidServiceClient,
        build_screen_audio_offer, build_screen_video_offer, build_start_audio_parameters,
        build_start_video_parameters,
    },
    core_device_proxy::CoreDeviceProxy,
    provider::UsbmuxdProvider,
    rsd::RsdHandshake,
    usbmuxd::{UsbmuxdAddr, UsbmuxdConnection},
};
use serde::Serialize;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::mpsc::UnboundedSender;

use super::hevc::{parse_sps, remove_emulation_prevention};

/// What *we* (the controller) support — NOT the device's mask. Device Hub
/// sends 140 for screen sharing; sending the device's own larger mask makes
/// the negotiator produce an invalid video config (verified by the `idevice`
/// reference tool, `tools/src/coredevice_stream.rs`).
const CLIENT_SUPPORTED_FEATURES: u64 = 140;

/// Where progress/error lines go. `stream` is a short tag (`"meta"`, `"err"`);
/// `line` is the message. Each shell supplies its own sink: the Tauri wrapper
/// emits a `coredevice:mirror-log` event, a gpui caller would push into a
/// `Model`/channel the UI subscribes to.
pub type LogSink = Arc<dyn Fn(&str, String) + Send + Sync>;

fn mlog(sink: &LogSink, stream: &str, line: impl Into<String>) {
    sink(stream, line.into());
}

/// One input action, sent into the running session's dedicated thread so it
/// reuses the already-open HID client instead of standing up a new tunnel
/// per tap (which would both be slow and, per the HID module's own docs,
/// require its own freshly-authenticating media stream).
enum HidCommand {
    Tap { x: u16, y: u16 },
    Swipe { x1: u16, y1: u16, x2: u16, y2: u16, steps: u32, delay_ms: u64 },
}

struct MirrorHandle {
    stop_tx: tokio::sync::oneshot::Sender<()>,
    hid_tx: tokio::sync::mpsc::UnboundedSender<HidCommand>,
}

fn session() -> &'static Mutex<Option<MirrorHandle>> {
    static S: OnceLock<Mutex<Option<MirrorHandle>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(None))
}

#[derive(Serialize)]
pub struct MirrorStartResult {
    pub started: bool,
}

/// Kicks off the mirror and returns immediately; progress and errors stream
/// via `log` (see [`LogSink`]), not this function's return value.
///
/// Why fire-and-forget rather than `.await`ing setup inline: the `idevice`
/// crate's connection methods (`IdeviceService::connect`, `RsdService::
/// connect_rsd`) are `async fn`s in traits taking `&dyn Trait` / elided-lifetime
/// parameters. Calling them directly from inside a `#[tauri::command]` hits a
/// known rustc limitation — `tauri::generate_handler!` requires the command's
/// future to be `Send` for *every* possible lifetime, but these methods'
/// opaque return types only prove `Send` for *some* lifetime ("implementation
/// of `Send` is not general enough"). It isn't fixable from call sites one at
/// a time (each new `idevice` call hits it again); the real fix is to never
/// let any `idevice` call become part of a command's own returned future —
/// which running the whole session on its own thread, below, also happens to
/// guarantee regardless of which shell calls in.
pub fn start(udid: String, log: LogSink) -> Result<MirrorStartResult, String> {
    {
        let guard = session().lock().unwrap();
        if guard.is_some() {
            return Err("CoreDevice mirror already running. Stop it first.".into());
        }
    }

    let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
    let (hid_tx, hid_rx) = tokio::sync::mpsc::unbounded_channel::<HidCommand>();
    // A second handle to the same channel: the click-on-video mouse bridge
    // (spawned once mpv is up, inside `receive_loop`) pushes into it exactly
    // like `hid_tap`/`hid_swipe` do — same queue, same HID client.
    let hid_tx_for_mouse_bridge = hid_tx.clone();
    *session().lock().unwrap() = Some(MirrorHandle { stop_tx, hid_tx });

    // Dedicated OS thread + its own `current_thread` runtime, not
    // `tokio::spawn`/`tauri::async_runtime::spawn`: `idevice`'s async-fn-in-
    // trait methods (see doc comment above) can't satisfy a multi-threaded
    // runtime's "Send for every lifetime" task bound, but `Runtime::block_on`
    // on a dedicated thread's own local runtime has no `Send` bound at all.
    // This sidesteps the rustc limitation entirely instead of fighting it
    // call by call, and works identically regardless of which shell (Tauri's
    // async command, or a gpui background task) started it.
    std::thread::spawn(move || match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(rt) => rt.block_on(run_session(log, udid, stop_rx, hid_rx, hid_tx_for_mouse_bridge)),
        Err(e) => eprintln!("[coredevice mirror] failed to start session runtime: {e}"),
    });

    Ok(MirrorStartResult { started: true })
}

/// Send one input action to the running mirror's HID client. Errors if no
/// mirror is running — the device drops HID events without an active media
/// stream anyway, so there is nothing useful to do without one.
pub fn hid_tap(x: u16, y: u16) -> Result<(), String> {
    send_hid(HidCommand::Tap { x, y })
}

/// Swipe/drag from one point to another. `steps`/`delay_ms` default to a
/// gentle, recognizer-friendly pace (`idevice`'s own default: too fast reads
/// as a tap, not a drag).
pub fn hid_swipe(x1: u16, y1: u16, x2: u16, y2: u16, steps: Option<u32>, delay_ms: Option<u64>) -> Result<(), String> {
    send_hid(HidCommand::Swipe {
        x1,
        y1,
        x2,
        y2,
        steps: steps.unwrap_or(12),
        delay_ms: delay_ms.unwrap_or(12),
    })
}

pub fn stop() -> Result<(), String> {
    if let Some(handle) = session().lock().unwrap().take() {
        let _ = handle.stop_tx.send(());
    }
    Ok(())
}

fn send_hid(cmd: HidCommand) -> Result<(), String> {
    let guard = session().lock().unwrap();
    let handle = guard.as_ref().ok_or("CoreDevice mirror is not running.")?;
    handle.hid_tx.send(cmd).map_err(|_| "mirror session has already stopped".to_string())
}

/// Device resolution → tunnel → DisplayService negotiation → receive loop,
/// all in one independently Send-checked task. On any setup failure this
/// clears the session slot itself (the happy path's cleanup lives at the end
/// of [`receive_loop`], which setup failure never reaches).
async fn run_session(
    log: LogSink,
    udid: String,
    stop_rx: tokio::sync::oneshot::Receiver<()>,
    hid_rx: tokio::sync::mpsc::UnboundedReceiver<HidCommand>,
    hid_tx_for_mouse_bridge: UnboundedSender<HidCommand>,
) {
    match setup_session(&log, udid).await {
        Ok(session_data) => receive_loop(log, session_data, stop_rx, hid_rx, hid_tx_for_mouse_bridge).await,
        Err(e) => {
            mlog(&log, "err", e);
            *session().lock().unwrap() = None;
        }
    }
}

async fn setup_session(log: &LogSink, udid: String) -> Result<ScreenSession, String> {
    mlog(log, "meta", format!("resolving device {udid} over usbmux…"));
    let provider = provider_for_udid(udid).await?;

    let proxy = CoreDeviceProxy::connect(&provider)
        .await
        .map_err(|e| format!("CoreDeviceProxy connect failed: {e:?} — is the device paired and unlocked?"))?;
    let rsd_port = proxy.tunnel_info().server_rsd_port;
    let adapter = proxy
        .create_software_tunnel()
        .map_err(|e| format!("software tunnel failed: {e:?}"))?;
    let mut adapter = adapter.to_async_handle();
    let stream = adapter
        .connect(rsd_port)
        .await
        .map_err(|e| format!("RSD connect failed: {e:?}"))?;
    let mut handshake = RsdHandshake::new(stream)
        .await
        .map_err(|e| format!("RSD handshake failed: {e:?}"))?;
    mlog(log, "meta", "RSD tunnel up, negotiating DisplayService…");

    start_screen_media_stream(log.clone(), &mut adapter, &mut handshake, 1).await
}

async fn provider_for_udid(udid: String) -> Result<UsbmuxdProvider, String> {
    let mut conn = UsbmuxdConnection::default()
        .await
        .map_err(|e| format!("usbmuxd connect failed: {e:?} (Apple Mobile Device Service not running?)"))?;
    // Not `conn.get_device(&udid)`: that method's own elided `&str` parameter
    // lifetime makes its generated Future fail rustc's "Send for every
    // possible input lifetime" check once nested inside an async task spawned
    // the usual way (same HRTB class as the fix above) — and it's in the
    // dependency, not editable here. `get_devices()` takes no borrowed
    // argument, so it isn't affected; filter locally instead.
    let devices = conn
        .get_devices()
        .await
        .map_err(|e| format!("usbmuxd device list failed: {e:?}"))?;
    let device = devices
        .into_iter()
        .find(|d| d.udid == udid)
        .ok_or_else(|| format!("device {udid} not found via usbmux"))?;
    Ok(device.to_provider(UsbmuxdAddr::default(), "cyberifrit-coredevice-mirror"))
}

/// One live screen-media session: the connected `DisplayServiceClient`, the
/// bound UDP socket the device streams video RTP to, and the HID client that
/// delivers tap/swipe input (only authenticated while this media stream runs).
struct ScreenSession {
    client: idevice::core_device::DisplayServiceClient<Box<dyn idevice::ReadWrite>>,
    video_udp: idevice::tcp::handle::UdpSocketHandle,
    hid: UniversalHidServiceClient<Box<dyn idevice::ReadWrite>>,
}

/// Start the audio-then-video screen-sharing session, exactly as Device Hub
/// does: an audio stream establishes the session, then video rides the same
/// `clientSessionID`. Ported from `idevice`'s own reference tool
/// (`tools/src/coredevice_stream.rs::start_screen_media_stream`) — that
/// function lives in their CLI binary, not the library, so it isn't
/// importable; the logic below is unchanged, just re-targeted at our logging.
async fn start_screen_media_stream(
    log: LogSink,
    adapter: &mut idevice::tcp::handle::AdapterHandle,
    handshake: &mut RsdHandshake,
    display_id: i64,
) -> Result<ScreenSession, String> {
    let mut client = idevice::core_device::DisplayServiceClient::connect_rsd(adapter, handshake)
        .await
        .map_err(|e| format!("no display service: {e:?}"))?;
    let log = &log;

    let audio_udp = adapter
        .bind_udp(0)
        .await
        .map_err(|e| format!("bind_udp(audio) failed: {e:?}"))?;
    let video_udp = adapter
        .bind_udp(0)
        .await
        .map_err(|e| format!("bind_udp(video) failed: {e:?}"))?;
    let receiver_ip = adapter.host_ip().to_string();
    let audio_receiver_port = audio_udp.local_port();
    let receiver_port = video_udp.local_port();
    let sender_ip = adapter.peer_ip().to_string();
    mlog(log, "meta", format!("video receiver = {receiver_ip}:{receiver_port}"));

    // VCCallInfoBlob describing this (host) endpoint. Values mirror a captured
    // Device Hub offer the device accepted (see idevice's coredevice_stream.rs).
    let call_info = CallInfoBlob {
        call_id: 0,
        client_version: 1,
        device_type: "Mac17,7".into(),
        framework_version: "2205.3.1".into(),
        os_version: "25F71".into(),
        device_name: None,
        audio_device_uid: None,
    };

    let client_session_id = uuid::Uuid::new_v4();

    let audio_call_id = uuid::Uuid::new_v4().to_string().to_uppercase();
    let audio_offer = build_screen_audio_offer(&audio_call_id, &call_info)
        .map_err(|e| format!("audio offer build failed: {e:?}"))?;
    let audio_params = build_start_audio_parameters(
        &receiver_ip,
        audio_receiver_port,
        &sender_ip,
        50000,
        audio_offer,
        CLIENT_SUPPORTED_FEATURES,
        client_session_id,
    );
    client
        .start_media_stream(audio_params)
        .await
        .map_err(|e| format!("audio startMediaStream failed: {e:?}"))?;
    mlog(log, "meta", format!("audio stream started (session {client_session_id})"));

    let video_call_id = uuid::Uuid::new_v4().to_string().to_uppercase();
    let our_ssrc = uuid::Uuid::new_v4().as_u128() as u32;
    let video_offer = build_screen_video_offer(&video_call_id, &call_info, our_ssrc)
        .map_err(|e| format!("video offer build failed: {e:?}"))?;
    let video_params = build_start_video_parameters(
        &receiver_ip,
        receiver_port,
        &sender_ip,
        50001,
        video_offer,
        CLIENT_SUPPORTED_FEATURES,
        display_id,
        client_session_id,
    );
    client
        .start_media_stream(video_params)
        .await
        .map_err(|e| format!("video startMediaStream failed: {e:?}"))?;
    mlog(log, "meta", format!("video stream started (session {client_session_id})"));

    // Opened AFTER the media stream starts: `hid`'s own docs are explicit that
    // the device drops every synthetic HID event — taps, keys, all of it —
    // unless a displayservice stream is already active. Same tunnel/handshake,
    // a separate multiplexed RemoteXPC connection (RSD services are designed
    // to run concurrently over one tunnel).
    let hid = UniversalHidServiceClient::connect_rsd(adapter, handshake)
        .await
        .map_err(|e| format!("no HID service: {e:?}"))?;
    mlog(log, "meta", "HID input ready (tap/swipe)");

    Ok(ScreenSession { client, video_udp, hid })
}

/// Receive RTP, depacketize HEVC, and feed a lazily-spawned `mpv` with a
/// hardware-decode low-latency profile. `mpv` starts once the first SPS NAL
/// is seen (its dimensions size the window, same as `omarchy`'s `DirectPlayer`).
async fn receive_loop(
    log: LogSink,
    mut session: ScreenSession,
    mut stop_rx: tokio::sync::oneshot::Receiver<()>,
    mut hid_rx: tokio::sync::mpsc::UnboundedReceiver<HidCommand>,
    hid_tx_for_mouse_bridge: UnboundedSender<HidCommand>,
) {
    let mut depacketizer = HevcDepacketizer::new();
    let mut mpv: Option<Child> = None;
    let mut pending: Vec<u8> = Vec::new();

    loop {
        let recv = tokio::time::timeout(Duration::from_secs(10), session.video_udp.recv());
        tokio::select! {
            _ = &mut stop_rx => {
                mlog(&log, "meta", "stop requested");
                break;
            }
            hid_cmd = hid_rx.recv() => {
                let Some(hid_cmd) = hid_cmd else { continue };
                let result = match hid_cmd {
                    HidCommand::Tap { x, y } => session.hid.tap(x, y).await,
                    HidCommand::Swipe { x1, y1, x2, y2, steps, delay_ms } => {
                        session.hid.drag(x1, y1, x2, y2, steps, delay_ms).await
                    }
                };
                if let Err(e) = result {
                    mlog(&log, "err", format!("HID send failed: {e:?}"));
                }
            }
            result = recv => {
                match result {
                    Ok(Ok(dg)) => {
                        let Some(pkt) = RtpPacket::parse(&dg.data) else { continue };
                        depacketizer.push(pkt.sequence_number, pkt.timestamp, pkt.payload);
                        let out = depacketizer.take_output();
                        if out.is_empty() {
                            continue;
                        }
                        if mpv.is_none() {
                            if buffer_until_sps(&mut pending, &out) {
                                mlog(&log, "err", "no SPS in buffered video; discarded it, waiting for the next keyframe");
                            }
                            if let Some(dims) = first_sps_dims(&pending) {
                                mlog(&log, "meta", format!("stream is {}x{} — starting mpv", dims.0, dims.1));
                                let ipc_path = mpv_ipc_path();
                                match spawn_mpv(&ipc_path) {
                                    Ok(mut child) => {
                                        if let Some(stdin) = child.stdin.as_mut() {
                                            let _ = stdin.write_all(&pending).await;
                                        }
                                        mpv = Some(child);
                                        pending.clear();
                                        tokio::spawn(run_mouse_bridge(
                                            log.clone(),
                                            ipc_path,
                                            dims,
                                            hid_tx_for_mouse_bridge.clone(),
                                        ));
                                    }
                                    Err(e) => {
                                        mlog(&log, "err", format!("mpv spawn failed: {e}"));
                                        break;
                                    }
                                }
                            }
                        } else if let Some(child) = mpv.as_mut() {
                            if let Some(stdin) = child.stdin.as_mut() {
                                if stdin.write_all(&out).await.is_err() {
                                    mlog(&log, "meta", "mpv closed its input; stopping");
                                    break;
                                }
                            }
                        }
                    }
                    Ok(Err(e)) => {
                        mlog(&log, "err", format!("udp recv error: {e:?}"));
                        break;
                    }
                    Err(_) => {
                        mlog(&log, "err", "no RTP for 10s; stopping");
                        break;
                    }
                }
            }
        }
    }

    if let Err(e) = session.client.stop_media_stream().await {
        mlog(&log, "err", format!("stop_media_stream failed: {e:?}"));
    }
    if let Some(mut child) = mpv.take() {
        let _ = child.kill().await;
    }
    *session_slot().lock().unwrap() = None;
    mlog(&log, "meta", "mirror stopped");
}

/// Same static as [`session`], under a name that doesn't collide with the
/// `session: ScreenSession` parameter in scope here.
fn session_slot() -> &'static Mutex<Option<MirrorHandle>> {
    session()
}

/// Most HEVC held while waiting for the first SPS. Past this it was lost or
/// unparseable, and the buffer would otherwise grow at the stream bitrate.
const MAX_PENDING_BYTES: usize = 4 * 1024 * 1024;

/// Append `chunk` to the pre-SPS buffer, first discarding the backlog if the
/// result would exceed [`MAX_PENDING_BYTES`]. Returns true when it discarded.
fn buffer_until_sps(pending: &mut Vec<u8>, chunk: &[u8]) -> bool {
    let overflow = pending.len().saturating_add(chunk.len()) > MAX_PENDING_BYTES;
    if overflow {
        *pending = Vec::new();
    }
    if chunk.len() <= MAX_PENDING_BYTES {
        pending.extend_from_slice(chunk);
    }
    overflow
}

/// Scan accumulated Annex-B bytes for the first SPS NAL (type 33) and parse
/// its picture dimensions. `None` until a full SPS has arrived.
fn first_sps_dims(annexb: &[u8]) -> Option<(u32, u32)> {
    for nal in split_annexb(annexb) {
        if nal.len() < 2 {
            continue;
        }
        let nal_type = (nal[0] >> 1) & 0x3F;
        if nal_type == 33 {
            let rbsp = remove_emulation_prevention(&nal[2..]);
            if let Some(info) = parse_sps(&rbsp) {
                return Some((info.pic_width_in_luma_samples, info.pic_height_in_luma_samples));
            }
        }
    }
    None
}

/// Split an Annex-B byte stream on `00 00 00 01` / `00 00 01` start codes,
/// returning each NAL unit's payload (start code excluded).
fn split_annexb(data: &[u8]) -> Vec<&[u8]> {
    // (payload_start, start_code_start) for each NAL found, in order.
    let mut marks: Vec<(usize, usize)> = Vec::new();
    let mut i = 0usize;
    while i + 3 <= data.len() {
        if data[i] == 0 && data[i + 1] == 0 {
            if i + 4 <= data.len() && data[i + 2] == 0 && data[i + 3] == 1 {
                marks.push((i + 4, i));
                i += 4;
                continue;
            }
            if data[i + 2] == 1 {
                marks.push((i + 3, i));
                i += 3;
                continue;
            }
        }
        i += 1;
    }
    marks
        .iter()
        .enumerate()
        .map(|(idx, &(payload_start, _))| {
            // Each NAL ends right where the next one's start code begins.
            let end = marks.get(idx + 1).map_or(data.len(), |&(_, next_sc)| next_sc);
            &data[payload_start..end]
        })
        .collect()
}

/// Spawn `mpv` with the same low-latency, hardware-decode profile
/// `omarchy-iphone-mirror`'s `DirectPlayer` uses, reading raw HEVC from stdin.
/// `ipc_path` is where [`run_mouse_bridge`] connects for click-on-video input.
fn spawn_mpv(ipc_path: &str) -> std::io::Result<Child> {
    let input_conf = write_input_conf()?;
    Command::new("mpv")
        .args([
            "--no-config",
            "--profile=low-latency",
            "--title=iPhone — Mirror",
            "--hwdec=auto-safe",
            "--osc=no",
            "--cursor-autohide=no",
            "--input-cursor=yes",
            "--window-dragging=no",
            "--input-builtin-dragging=no",
            "--input-builtin-bindings=no",
            "--load-scripts=no",
            "--no-audio",
            "--untimed",
            "--cache=no",
            "--demuxer-readahead-secs=0",
            "--demuxer-lavf-format=hevc",
            "--demuxer-lavf-probesize=32",
            "--demuxer-lavf-analyzeduration=0",
            "--demuxer-lavf-o=fflags=+flush_packets",
            "--vd-lavc-threads=1",
            "--interpolation=no",
            "--input-default-bindings=no",
            "--input-terminal=no",
            "--no-terminal",
            "--msg-level=all=warn",
        ])
        .arg(format!("--input-ipc-server={ipc_path}"))
        .arg(format!("--input-conf={}", input_conf.display()))
        .arg("-")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
}

/// Where mpv's JSON IPC server listens. Windows named pipes and Unix domain
/// sockets both use a filesystem-ish path, but the Windows form is a special
/// `\\.\pipe\...` namespace mpv parses natively (not a real file on disk).
fn mpv_ipc_path() -> String {
    #[cfg(windows)]
    {
        "\\\\.\\pipe\\cyberifrit-coredevice-mirror".to_string()
    }
    #[cfg(not(windows))]
    {
        let path = std::env::temp_dir().join("cyberifrit-coredevice-mirror.sock");
        let _ = std::fs::remove_file(&path); // drop a stale socket from a crashed prior run
        path.to_string_lossy().into_owned()
    }
}

/// Write the minimal `input.conf` the mouse bridge depends on: both bindings
/// just announce the edge (down/up) over IPC as a `client-message` event —
/// `run_mouse_bridge` fetches the actual position itself via `mouse-pos`, so
/// no coordinates need to round-trip through mpv's key-binding syntax.
fn write_input_conf() -> std::io::Result<std::path::PathBuf> {
    let dir = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .map(|h| std::path::PathBuf::from(h).join(".cyber-ifrit"))
        .unwrap_or_else(|_| std::env::temp_dir());
    std::fs::create_dir_all(&dir)?;
    let path = dir.join("mpv-mirror-input.conf");
    std::fs::write(&path, "MBTN_LEFT script-message mirror-down\nMBTN_LEFT-up script-message mirror-up\n")?;
    Ok(path)
}

/// Platform-specific connect, unified behind boxed `AsyncRead`/`AsyncWrite`
/// halves so the rest of [`run_mouse_bridge`] doesn't need to know which.
/// Retries briefly: mpv needs a moment after spawn to open the IPC listener.
async fn connect_mpv_ipc(
    path: &str,
) -> std::io::Result<(
    Box<dyn tokio::io::AsyncRead + Unpin + Send>,
    Box<dyn tokio::io::AsyncWrite + Unpin + Send>,
)> {
    let mut last_err = None;
    for _ in 0..40 {
        #[cfg(windows)]
        let attempt = tokio::net::windows::named_pipe::ClientOptions::new().open(path);
        #[cfg(not(windows))]
        let attempt = tokio::net::UnixStream::connect(path).await;

        match attempt {
            Ok(stream) => {
                let (r, w) = tokio::io::split(stream);
                return Ok((Box::new(r), Box::new(w)));
            }
            Err(e) => last_err = Some(e),
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    Err(last_err.unwrap_or_else(|| std::io::Error::other("mpv IPC connect timed out")))
}

/// What we're waiting for the next matching `request_id` reply to resolve.
enum PendingReply {
    OsdWidth,
    OsdHeight,
    MouseDown,
    MouseUp,
}

/// Bridges real mouse clicks on the mpv window into HID taps/swipes on the
/// device. mpv has no "mouse button pressed" property to poll, so `input.conf`
/// (written by [`write_input_conf`]) binds `MBTN_LEFT`/`MBTN_LEFT-up` to
/// `script-message`, which arrives here as a `client-message` IPC event; on
/// each edge we fetch the live `mouse-pos` (normalized to mpv's OSD pixel
/// space) and scale it into the device's native pixel space using the
/// `osd-width`/`osd-height` properties and the video dimensions already known
/// from the stream's own SPS. Self-terminating: the pipe closes when mpv does.
async fn run_mouse_bridge(log: LogSink, ipc_path: String, dims: (u32, u32), hid_tx: UnboundedSender<HidCommand>) {
    let (reader, mut writer) = match connect_mpv_ipc(&ipc_path).await {
        Ok(pair) => pair,
        Err(e) => {
            mlog(&log, "err", format!("mouse bridge: mpv IPC connect failed: {e}"));
            return;
        }
    };
    let mut lines = BufReader::new(reader).lines();
    let (video_w, video_h) = (dims.0 as f64, dims.1 as f64);

    async fn send(writer: &mut (impl tokio::io::AsyncWrite + Unpin), req_id: u64, property_or_command: &serde_json::Value) {
        let mut msg = property_or_command.clone();
        if let Some(obj) = msg.as_object_mut() {
            obj.insert("request_id".into(), serde_json::json!(req_id));
        }
        let mut line = msg.to_string();
        line.push('\n');
        let _ = writer.write_all(line.as_bytes()).await;
    }

    let mut req_id: u64 = 1;
    let mut pending: std::collections::HashMap<u64, PendingReply> = std::collections::HashMap::new();
    let mut osd_w: Option<f64> = None;
    let mut osd_h: Option<f64> = None;
    let mut down_pos: Option<(f64, f64)> = None;

    // mpv's OSD dimensions are stable for the window's lifetime (no resize
    // handling here — a follow-up, not needed for a first working bridge).
    req_id += 1;
    pending.insert(req_id, PendingReply::OsdWidth);
    send(&mut writer, req_id, &serde_json::json!({"command": ["get_property", "osd-width"]})).await;
    req_id += 1;
    pending.insert(req_id, PendingReply::OsdHeight);
    send(&mut writer, req_id, &serde_json::json!({"command": ["get_property", "osd-height"]})).await;

    while let Ok(Some(line)) = lines.next_line().await {
        let Ok(msg) = serde_json::from_str::<serde_json::Value>(&line) else { continue };

        if let Some(args) = msg.get("event").and_then(|e| e.as_str()).filter(|e| *e == "client-message").and_then(|_| msg.get("args")).and_then(|a| a.as_array()) {
            let Some(kind) = args.first().and_then(|v| v.as_str()) else { continue };
            let edge = match kind {
                "mirror-down" => PendingReply::MouseDown,
                "mirror-up" => PendingReply::MouseUp,
                _ => continue,
            };
            req_id += 1;
            pending.insert(req_id, edge);
            send(&mut writer, req_id, &serde_json::json!({"command": ["get_property", "mouse-pos"]})).await;
            continue;
        }

        let Some(rid) = msg.get("request_id").and_then(|v| v.as_u64()) else { continue };
        let Some(kind) = pending.remove(&rid) else { continue };
        let data = msg.get("data");

        match kind {
            PendingReply::OsdWidth => osd_w = data.and_then(|d| d.as_f64()),
            PendingReply::OsdHeight => osd_h = data.and_then(|d| d.as_f64()),
            PendingReply::MouseDown => {
                down_pos = data.and_then(|d| Some((d.get("x")?.as_f64()?, d.get("y")?.as_f64()?)));
            }
            PendingReply::MouseUp => {
                let (Some(ow), Some(oh)) = (osd_w, osd_h) else { continue };
                if ow <= 0.0 || oh <= 0.0 {
                    continue;
                }
                let Some((dx, dy)) = down_pos.take() else { continue };
                let Some((ux, uy)) = data.and_then(|d| Some((d.get("x")?.as_f64()?, d.get("y")?.as_f64()?))) else { continue };

                let scale = |x: f64, y: f64| -> (u16, u16) {
                    let sx = ((x / ow) * video_w).round().clamp(0.0, video_w - 1.0);
                    let sy = ((y / oh) * video_h).round().clamp(0.0, video_h - 1.0);
                    (sx as u16, sy as u16)
                };
                let (x1, y1) = scale(dx, dy);
                let (x2, y2) = scale(ux, uy);

                let cmd = if (x1 as i32 - x2 as i32).abs() < 6 && (y1 as i32 - y2 as i32).abs() < 6 {
                    HidCommand::Tap { x: x1, y: y1 }
                } else {
                    HidCommand::Swipe { x1, y1, x2, y2, steps: 12, delay_ms: 12 }
                };
                if hid_tx.send(cmd).is_err() {
                    break; // session stopped
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pre_sps_buffer_never_exceeds_its_cap() {
        let mut pending = Vec::new();
        let chunk = vec![0u8; 1024 * 1024];
        let mut discards = 0;
        for _ in 0..20 {
            discards += usize::from(buffer_until_sps(&mut pending, &chunk));
            assert!(pending.len() <= MAX_PENDING_BYTES);
        }
        assert_eq!(discards, 4);

        assert!(buffer_until_sps(&mut pending, &vec![0u8; MAX_PENDING_BYTES + 1]));
        assert!(pending.is_empty());
    }
}
