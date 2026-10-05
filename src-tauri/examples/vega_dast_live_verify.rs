//! End-to-end verification that the Vega DAST scanner finds a real SQL
//! injection on a live HTTP target, through the IDE's own `run_campaign` path
//! — and that its authorization gate refuses an unauthorized scan.
//!
//! The "target" is an intentionally-vulnerable HTTP server this process
//! starts and owns on localhost, so no external authorization is needed (you
//! are scanning your own fixture). It models the classic error-based case:
//! `GET /item?id=1` is a parametric path the crawler discovers from the index,
//! and any `id` value containing a SQL metacharacter makes it emit a MySQL
//! syntax-error page — exactly what `run_error_based_sqli` detects.
//!
//! Run with: cargo run --example vega_dast_live_verify

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use vscode_rust_app_lib::vega::campaign::{run_campaign, VegaScanOptions};

/// Vulnerable fixture app. Serves until `stop` flips. One thread, one request
/// at a time is plenty for a crawl of two paths.
fn spawn_vuln_server(stop: Arc<AtomicBool>) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    listener.set_nonblocking(true).expect("nonblocking");
    let port = listener.local_addr().unwrap().port();

    std::thread::spawn(move || {
        while !stop.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let mut buf = [0u8; 4096];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let line = req.lines().next().unwrap_or("");
                    let path = line.split_whitespace().nth(1).unwrap_or("/");

                    let body = route(path);
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(resp.as_bytes());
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

fn route(path: &str) -> String {
    if let Some(q) = path.strip_prefix("/item?") {
        // Extract the `id` value.
        let id = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("id="))
            .unwrap_or("");
        // A real metacharacter in the value breaks the "query" -> DB error,
        // exactly like an unsanitized `... WHERE id='$id'`. Decode the few
        // escapes the scanner's payloads actually use.
        let decoded = id
            .replace("%27", "'")
            .replace("%22", "\"")
            .replace("%60", "`")
            .replace("%5C", "\\");
        if decoded.contains('\'') || decoded.contains('"') || decoded.contains('`') || decoded.contains('\\') {
            return "<html><body>You have an error in your SQL syntax; \
                check the manual that corresponds to your MySQL server version near \
                '' at line 1</body></html>"
                .to_string();
        }
        return format!("<html><body>Product #{decoded}: Widget, in stock</body></html>");
    }
    // Index: link the parametric path so the crawler discovers it.
    "<html><body><h1>Shop</h1><a href=\"/item?id=1\">View item 1</a></body></html>".to_string()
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

    let stop = Arc::new(AtomicBool::new(false));
    let port = spawn_vuln_server(stop.clone());
    let target = format!("http://127.0.0.1:{port}/");
    println!("vulnerable fixture on {target}");

    println!("== 1. Authorization gate refuses an unauthorized scan ==");
    let unauth = run_campaign(VegaScanOptions {
        target_url: target.clone(),
        authorized: false,
        max_pages: Some(8),
        max_depth: Some(2),
        injection_modules: None,
        run_passive: Some(false),
        ai_triage: Some(false),
        ai_model: None,
        inference_url: None,
        session_cookie: None,
    })
    .await;
    check("unauthorized scan returns Err (the authorization gate)", unauth.is_err());

    println!("== 2. Authorized scan finds the SQL injection ==");
    let result = run_campaign(VegaScanOptions {
        target_url: target.clone(),
        authorized: true,
        max_pages: Some(8),
        max_depth: Some(2),
        injection_modules: None,
        run_passive: Some(false),
        ai_triage: Some(false),
        ai_model: None,
        inference_url: None,
        session_cookie: None,
    })
    .await;

    match result {
        Ok(scan) => {
            println!("  paths scanned: {}, alerts: {}", scan.paths_scanned, scan.alerts.len());
            for a in &scan.alerts {
                println!("    - [{:?}] {} @ {}", a.severity, a.title, a.resource);
            }
            check("scan completed and crawled the parametric path", scan.paths_scanned > 0);
            let sqli = scan.alerts.iter().find(|a| {
                let t = a.title.to_lowercase();
                t.contains("sql") || a.type_key.to_lowercase().contains("sql")
            });
            check("a SQL injection alert was raised on /item?id", sqli.is_some());
            if let Some(a) = sqli {
                check(
                    "the alert points at the vulnerable resource",
                    a.resource.contains("/item"),
                );
            }
        }
        Err(e) => {
            println!("  scan errored: {e}");
            check("authorized scan completed", false);
        }
    }

    stop.store(true, Ordering::Relaxed);

    println!();
    if failures == 0 {
        println!("ALL CHECKS PASSED — Vega DAST finds a real SQLi on a live target, and the auth gate holds.");
    } else {
        println!("{failures} CHECK(S) FAILED.");
        std::process::exit(1);
    }
}
