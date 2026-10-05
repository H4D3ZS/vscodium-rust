//! Device-independent verification of the WDA (WebDriverAgent) client — the
//! iOS device-control path used for tap/swipe/type/home. Driving a real device
//! needs the phone; verifying the client speaks WDA's wire protocol correctly
//! does not. A mock WDA server records every request the client makes and the
//! assertions check the exact endpoints + JSON bodies against the real
//! WebDriverAgent shapes.
//!
//! Run with: cargo run --example wda_client_live_verify

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use serde_json::Value;

use vscode_rust_app_lib::domain::mobile::wda_client::WdaClient;

#[derive(Clone, Debug)]
struct Req {
    method: String,
    path: String,
    body: String,
}

/// Minimal mock WebDriverAgent. Records each request and answers with the
/// canned JSON the real WDA would (a sessionId for `/session`, a window size,
/// `{"value":null}` for actions). One thread, sequential — the client makes
/// its calls in order.
fn spawn_mock_wda(log: Arc<Mutex<Vec<Req>>>, stop: Arc<std::sync::atomic::AtomicBool>) -> u16 {
    use std::sync::atomic::Ordering;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        while !stop.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut s, _)) => {
                    let mut buf = Vec::new();
                    let mut tmp = [0u8; 2048];
                    // Read headers (until CRLFCRLF), then the Content-Length body.
                    loop {
                        let n = s.read(&mut tmp).unwrap_or(0);
                        if n == 0 { break; }
                        buf.extend_from_slice(&tmp[..n]);
                        if let Some(hdr_end) = find_headers_end(&buf) {
                            let headers = String::from_utf8_lossy(&buf[..hdr_end]).to_string();
                            let clen = content_length(&headers);
                            let body_have = buf.len() - hdr_end;
                            if body_have >= clen {
                                break;
                            }
                        }
                    }
                    let text = String::from_utf8_lossy(&buf).to_string();
                    let first = text.lines().next().unwrap_or("").to_string();
                    let mut it = first.split_whitespace();
                    let method = it.next().unwrap_or("").to_string();
                    let path = it.next().unwrap_or("").to_string();
                    let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_string();

                    if let Ok(mut l) = log.lock() {
                        l.push(Req { method: method.clone(), path: path.clone(), body });
                    }

                    let payload = if path == "/session" {
                        r#"{"sessionId":"MOCK-SESSION-1","value":{"sessionId":"MOCK-SESSION-1"}}"#.to_string()
                    } else if path.ends_with("/window/size") {
                        r#"{"value":{"width":390,"height":844}}"#.to_string()
                    } else if path == "/status" {
                        r#"{"value":{"ready":true}}"#.to_string()
                    } else {
                        r#"{"value":null}"#.to_string()
                    };
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        payload.len(), payload
                    );
                    let _ = s.write_all(resp.as_bytes());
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

fn find_headers_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4)
}

fn content_length(headers: &str) -> usize {
    headers
        .lines()
        .find_map(|l| {
            let l = l.to_ascii_lowercase();
            l.strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0))
        })
        .unwrap_or(0)
}

#[tokio::main]
async fn main() {
    use std::sync::atomic::AtomicBool;
    let mut failures = 0u32;
    let mut check = |label: &str, cond: bool| {
        println!("  [{}] {label}", if cond { "PASS" } else { "FAIL" });
        if !cond {
            failures += 1;
        }
    };

    let log = Arc::new(Mutex::new(Vec::<Req>::new()));
    let stop = Arc::new(AtomicBool::new(false));
    let port = spawn_mock_wda(log.clone(), stop.clone());
    let base = format!("http://127.0.0.1:{port}");
    println!("mock WebDriverAgent on {base}");

    let mut wda = WdaClient::new(&base);

    println!("== drive the WDA device-control actions against the mock ==");
    let (w, h) = wda.window_size().await.unwrap_or((0.0, 0.0));
    check("window_size parsed the WDA value envelope", (w - 390.0).abs() < 0.001 && (h - 844.0).abs() < 0.001);

    wda.tap(120.0, 240.0).await.expect("tap");
    wda.swipe(10.0, 20.0, 300.0, 400.0, 0.5).await.expect("swipe");
    wda.type_text("Ab").await.expect("type");
    wda.home().await.expect("home");

    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    let reqs = log.lock().unwrap().clone();
    println!("  captured {} requests:", reqs.len());
    for r in &reqs {
        println!("    {} {}  {}", r.method, r.path, r.body);
    }

    let find = |needle: &str| reqs.iter().find(|r| r.path.contains(needle)).cloned();
    let body_json = |r: &Req| serde_json::from_str::<Value>(&r.body).unwrap_or(Value::Null);

    println!("== assert each request matches the WebDriverAgent wire shape ==");
    check("a session was created via POST /session", reqs.iter().any(|r| r.path == "/session" && r.method == "POST"));

    check(
        "tap -> POST /session/<id>/wda/tap/0 with {x,y}",
        find("/wda/tap/0").map(|r| {
            let b = body_json(&r);
            r.method == "POST" && r.path.contains("MOCK-SESSION-1")
                && b["x"].as_f64() == Some(120.0) && b["y"].as_f64() == Some(240.0)
        }).unwrap_or(false),
    );

    check(
        "swipe -> dragfromtoforduration with from/to/duration",
        find("dragfromtoforduration").map(|r| {
            let b = body_json(&r);
            b["fromX"].as_f64() == Some(10.0) && b["fromY"].as_f64() == Some(20.0)
                && b["toX"].as_f64() == Some(300.0) && b["toY"].as_f64() == Some(400.0)
                && b["duration"].as_f64() == Some(0.5)
        }).unwrap_or(false),
    );

    check(
        "type_text -> /wda/keys with a per-character value array",
        find("/wda/keys").map(|r| {
            let b = body_json(&r);
            b["value"].as_array().map(|a| a.len() == 2 && a[0] == "A" && a[1] == "b").unwrap_or(false)
        }).unwrap_or(false),
    );

    check(
        "home -> session-less POST /wda/homescreen",
        reqs.iter().any(|r| r.path == "/wda/homescreen" && r.method == "POST"),
    );

    println!();
    if failures == 0 {
        println!("ALL CHECKS PASSED — the WDA client speaks correct WebDriverAgent protocol (device-control request shaping).");
    } else {
        println!("{failures} CHECK(S) FAILED.");
        std::process::exit(1);
    }
}
