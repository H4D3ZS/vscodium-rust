//! Device-independent verification of the ioscpy bridge — the **native
//! jailbreak** mirror/control path (H.264 + native touch over the on-device
//! `ioscpyd` daemon, no WDA/signing). The jailbroken iPhone itself is the only
//! part that needs hardware; the wire protocol — the 32-byte `ICPY` frame
//! header, the HELLO/HELLO_ACK handshake, and the touch/action/video codecs —
//! is pure Rust and verifiable now.
//!
//! Two halves:
//!   1. A mock `ioscpyd` TCP server that speaks the real frame format, so
//!      `probe_daemon` is driven end-to-end: it must send a well-formed HELLO
//!      frame and parse the daemon's HELLO_ACK (version, token, capabilities).
//!   2. The public input/video codecs, asserted byte-for-byte against the
//!      documented layout.
//!
//! Run with: cargo run --example ioscpy_bridge_live_verify

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use vscode_rust_app_lib::domain::mobile::ioscpy_bridge::{
    encode_system_action, encode_touch, parse_video_payload, probe_daemon, SystemAction, TouchPhase,
    VIDEO_FLAG_H264, VIDEO_FLAG_KEYFRAME,
};

const MAGIC: u32 = 0x4943_5059; // "ICPY"
const HEADER: usize = 32;

/// Mock ioscpyd: accept one connection, read the host's HELLO frame, reply
/// with a HELLO_ACK frame (msg_type 2) carrying a JSON HelloAck. Records the
/// HELLO it received so the test can assert the host framed it correctly.
fn spawn_mock_ioscpyd(got_hello: Arc<std::sync::Mutex<Option<(u16, u16, Vec<u8>)>>>, stop: Arc<AtomicBool>) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        while !stop.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut s, _)) => {
                    // Read the host's HELLO frame: 32-byte header + payload.
                    let mut hdr = [0u8; HEADER];
                    if s.read_exact(&mut hdr).is_err() {
                        continue;
                    }
                    let magic = u32::from_be_bytes(hdr[0..4].try_into().unwrap());
                    let version = u16::from_be_bytes(hdr[4..6].try_into().unwrap());
                    let msg_type = u16::from_be_bytes(hdr[6..8].try_into().unwrap());
                    let plen = u32::from_be_bytes(hdr[28..32].try_into().unwrap()) as usize;
                    let mut payload = vec![0u8; plen];
                    let _ = s.read_exact(&mut payload);
                    if magic == MAGIC {
                        *got_hello.lock().unwrap() = Some((version, msg_type, payload));
                    }

                    // Reply HELLO_ACK (msg_type 2).
                    let ack = r#"{"daemon_version":"1.4.0","protocol_version":4,"session_token":"tok-abc123","capabilities":{"ios_version":"15.7","device_model":"iPhone11,8","jailbreak_layout":"rootless","stream_backends":["h264"],"input_backends":["iokit"],"clipboard":true,"keyboard":true}}"#;
                    let ackb = ack.as_bytes();
                    let mut out = [0u8; HEADER];
                    out[0..4].copy_from_slice(&MAGIC.to_be_bytes());
                    out[4..6].copy_from_slice(&4u16.to_be_bytes());
                    out[6..8].copy_from_slice(&2u16.to_be_bytes()); // HelloAck
                    out[28..32].copy_from_slice(&(ackb.len() as u32).to_be_bytes());
                    let _ = s.write_all(&out);
                    let _ = s.write_all(ackb);
                    let _ = s.flush();
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
    });
    port
}

fn main() {
    let mut failures = 0u32;
    let mut check = |label: &str, cond: bool| {
        println!("  [{}] {label}", if cond { "PASS" } else { "FAIL" });
        if !cond {
            failures += 1;
        }
    };

    // ── 1. Handshake over a real socket ──────────────────────────────────────
    println!("== 1. probe_daemon performs the ICPY HELLO/HELLO_ACK handshake ==");
    let got_hello = Arc::new(std::sync::Mutex::new(None));
    let stop = Arc::new(AtomicBool::new(false));
    let port = spawn_mock_ioscpyd(got_hello.clone(), stop.clone());

    match probe_daemon(port) {
        Ok(ack) => {
            println!("  HELLO_ACK: daemon {} proto {} token {}", ack.daemon_version, ack.protocol_version, ack.session_token);
            check("daemon version parsed", ack.daemon_version == "1.4.0");
            check("protocol version is 4", ack.protocol_version == 4);
            check("session token parsed", ack.session_token == "tok-abc123");
            check("capabilities parsed (device model)", ack.capabilities.device_model == "iPhone11,8");
        }
        Err(e) => {
            println!("  probe_daemon errored: {e}");
            check("probe_daemon succeeded", false);
        }
    }
    stop.store(true, Ordering::Relaxed);

    // Assert the host framed its HELLO correctly.
    if let Some((ver, mtype, payload)) = got_hello.lock().unwrap().clone() {
        check("host HELLO used protocol version 4", ver == 4);
        check("host HELLO used msg_type 1 (Hello)", mtype == 1);
        let json: serde_json::Value = serde_json::from_slice(&payload).unwrap_or(serde_json::Value::Null);
        check("host HELLO declared role=host", json["role"] == "host");
        check("host HELLO carried a nonce", json["nonce"].as_str().map(|s| !s.is_empty()).unwrap_or(false));
    } else {
        check("mock received a well-formed ICPY HELLO frame", false);
    }

    // ── 2. Input + video codecs, byte-exact ──────────────────────────────────
    println!("== 2. input/video codecs match the documented wire layout ==");
    // encode_touch: [phase, id, x_be(4), y_be(4)]
    let t = encode_touch(TouchPhase::Down, 0, 12.5f32, 34.0f32);
    check(
        "encode_touch layout: phase,id,x_be,y_be",
        t.len() == 10
            && t[0] == 0 /* Down */
            && t[1] == 0 /* id */
            && t[2..6] == 12.5f32.to_be_bytes()
            && t[6..10] == 34.0f32.to_be_bytes(),
    );

    // encode_system_action: u16 be (Home = 1)
    let a = encode_system_action(SystemAction::Home);
    check("encode_system_action Home -> 0x0001 be", a == vec![0x00, 0x01]);

    // parse_video_payload: [w(4), h(4), flags(4), len(4), data...]
    let mut vp = Vec::new();
    vp.extend_from_slice(&390u32.to_be_bytes());
    vp.extend_from_slice(&844u32.to_be_bytes());
    vp.extend_from_slice(&(VIDEO_FLAG_H264 | VIDEO_FLAG_KEYFRAME).to_be_bytes());
    let data = b"\x00\x00\x00\x01hevc-ish";
    vp.extend_from_slice(&(data.len() as u32).to_be_bytes());
    vp.extend_from_slice(data);
    match parse_video_payload(&vp) {
        Some(vf) => {
            check("video frame dimensions parsed", vf.width == 390 && vf.height == 844);
            check("video frame flags: h264 + keyframe", vf.is_h264() && vf.is_keyframe());
            check("video frame data sliced by length", vf.data == data);
        }
        None => check("parse_video_payload accepted a well-formed frame", false),
    }
    // A truncated payload must be rejected, not panic.
    check("parse_video_payload rejects a too-short buffer", parse_video_payload(&[0u8; 8]).is_none());

    println!();
    if failures == 0 {
        println!("ALL CHECKS PASSED — ioscpy native-jailbreak protocol (handshake + codecs) verified, no device.");
    } else {
        println!("{failures} CHECK(S) FAILED.");
        std::process::exit(1);
    }
}
