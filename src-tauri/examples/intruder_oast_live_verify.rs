//! Live verification of two more security tools against self-owned localhost
//! fixtures (no external authorization needed):
//!
//!   * **Intruder** — payload-set fuzzing with `§` substitution, concurrent
//!     firing, grep-matching, and modal-baseline anomaly detection. A fixture
//!     treats one specific id as "admin" (different status + body) so there is
//!     a real anomaly to find among a set of otherwise-uniform responses.
//!   * **OAST** — out-of-band interaction capture. Start the listener, mint a
//!     token, have a "server-side" fetch hit the token URL (the classic SSRF/
//!     blind-callback shape), and confirm the interaction is captured and
//!     correlates back to exactly that token.
//!
//! Run with: cargo run --example intruder_oast_live_verify

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use vscode_rust_app_lib::domain::security::{intruder, oast};

/// Fixture for Intruder: `GET /user?id=N`. id=1000 is the "admin" row — 403 +
/// a distinctive body ("ACCESS_DENIED_ADMIN"); every other id is a uniform
/// 200. So a set of ids with one admin among them has exactly one anomaly.
fn spawn_intruder_fixture(stop: Arc<AtomicBool>) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    listener.set_nonblocking(true).expect("nonblocking");
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        while !stop.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut s, _)) => {
                    let mut buf = [0u8; 2048];
                    let n = s.read(&mut buf).unwrap_or(0);
                    let line = String::from_utf8_lossy(&buf[..n]);
                    let path = line.lines().next().unwrap_or("").split_whitespace().nth(1).unwrap_or("/");
                    let id = path.split("id=").nth(1).unwrap_or("").trim();
                    let (code, status, body) = if id == "1000" {
                        (403, "403 Forbidden", "ACCESS_DENIED_ADMIN: insufficient privileges".to_string())
                    } else {
                        (200, "200 OK", format!("user {id}: ok"))
                    };
                    let resp = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(), body
                    );
                    let _ = code;
                    let _ = s.write_all(resp.as_bytes());
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                Err(_) => break,
            }
        }
    });
    port
}

#[tokio::main]
async fn main() {
    let mut failures = 0u32;
    let mut check = |label: &str, cond: bool| {
        println!("  [{}] {label}", if cond { "PASS" } else { "FAIL" });
        if !cond {
            failures += 1;
        }
    };

    // ── Intruder ────────────────────────────────────────────────────────────
    println!("== 1. Intruder: fuzz id=§, find the one anomalous (admin) response ==");
    let stop = Arc::new(AtomicBool::new(false));
    let iport = spawn_intruder_fixture(stop.clone());
    let payloads: Vec<String> = (1..=8).map(|n| (n * 100).to_string()).chain(["1000".to_string()]).collect();
    // ids: 100,200,...,800 (all 200/uniform) + 1000 (the admin anomaly).
    let result = intruder::run(intruder::IntruderRequest {
        method: "GET".into(),
        url: format!("http://127.0.0.1:{iport}/user?id=§"),
        headers: vec![],
        body: String::new(),
        payloads,
        grep: Some("ACCESS_DENIED_ADMIN".into()),
        follow_redirects: false,
        concurrency: Some(5),
    })
    .await;

    match result {
        Ok(r) => {
            println!("  fired {} payloads, {} anomalies", r.total, r.anomalies.len());
            check("all payloads fired", r.total == 9);
            let admin_hit = r.hits.iter().find(|h| h.payload == "1000");
            check("the admin id returned 403", admin_hit.map(|h| h.status == 403).unwrap_or(false));
            check("grep flagged the admin marker on that row", admin_hit.map(|h| h.grep_match).unwrap_or(false));
            check("grep did NOT match a normal row", r.hits.iter().filter(|h| h.payload != "1000").all(|h| !h.grep_match));
            // The anomaly detector should single out the 403 row against the modal 200/uniform baseline.
            let admin_idx = r.hits.iter().position(|h| h.payload == "1000");
            check(
                "anomaly detector flagged the admin row",
                admin_idx.map(|i| r.anomalies.contains(&i)).unwrap_or(false),
            );
        }
        Err(e) => {
            println!("  intruder errored: {e}");
            check("intruder ran", false);
        }
    }
    stop.store(true, Ordering::Relaxed);

    // ── OAST ──────────────────────────────────────────────────────────────────
    println!("== 2. OAST: capture an out-of-band callback and correlate it to its token ==");
    oast::clear();
    let bound = oast::start(0, Some("127.0.0.1".into())).await;
    match bound {
        Ok(port) => {
            println!("  OAST listener on 127.0.0.1:{port}");
            check("OAST reports running", oast::status().running);

            let payload = oast::register();
            println!("  minted token {} -> {}", payload.token, payload.http_url);

            // Simulate the target making the blind callback (what an SSRF/
            // injected URL would cause server-side). Fetch via a real client.
            let client = reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(5))
                .build()
                .unwrap();
            let url = format!("http://127.0.0.1:{port}/{}", payload.token);
            let got = client.get(&url).header("User-Agent", "victim-ssrf/1.0").send().await;
            check("the callback fetch reached the listener", got.is_ok());

            // Let the server record it.
            tokio::time::sleep(std::time::Duration::from_millis(150)).await;

            let all = oast::poll(None);
            println!("  interactions captured: {}", all.len());
            check("at least one interaction captured", !all.is_empty());

            let matched = oast::poll(Some(&payload.token));
            check("interaction correlates to the minted token", !matched.is_empty());
            check(
                "captured path carries the token",
                matched.iter().any(|i| i.path.contains(&payload.token)),
            );
            check(
                "a different token correlates to nothing",
                oast::poll(Some("nonexistent-token-xyz")).is_empty(),
            );

            oast::stop();
        }
        Err(e) => {
            println!("  OAST start errored: {e}");
            check("OAST started", false);
        }
    }

    println!();
    if failures == 0 {
        println!("ALL CHECKS PASSED — Intruder anomaly/grep and OAST callback-capture verified on live sockets.");
    } else {
        println!("{failures} CHECK(S) FAILED.");
        std::process::exit(1);
    }
}
