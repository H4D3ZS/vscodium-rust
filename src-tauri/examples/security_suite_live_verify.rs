//! Real-socket, self-contained verification of the security suite's
//! "collection -> confirmation" pipeline: Intercept Proxy captures live
//! traffic to a throwaway local target, chunk_secrets detects a planted
//! secret in sample bundle output, and the Correlation engine cross-
//! references the two into a "confirmed live" finding — the actual
//! mechanics CorrelationPanel/BundleIntel/Proxy claim to perform, exercised
//! against real sockets instead of only unit-level mocks.
//!
//! No external authorization needed: the "target" is a throwaway HTTP
//! server this process starts and owns on localhost. Run with:
//!   cargo run --example security_suite_live_verify
//!
//! Not wired into `cargo test` — it binds real ports and takes a moment;
//! run on demand when verifying this pipeline specifically.

use std::io::{Read, Write};
use std::net::TcpListener;

use vscode_rust_app_lib::domain::correlation::{CorrelationEngine, NetworkEvent, StaticFinding, StaticKind};
use vscode_rust_app_lib::domain::security::chunk_secrets;
use vscode_rust_app_lib::domain::security::intercept_proxy;

const PLANTED_SECRET: &str = "sk-fixture-9f8a7b6c5d4e3f2a1b0c";

/// Minimal fixture "target app": one plaintext HTTP response containing a
/// hardcoded secret in a header, simulating a real app that leaked one.
fn spawn_fixture_server() -> (std::thread::JoinHandle<()>, u16) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind fixture server");
    let port = listener.local_addr().unwrap().port();
    let handle = std::thread::spawn(move || {
        // Serve exactly one request then exit — this run only sends one.
        if let Ok((mut stream, _)) = listener.accept() {
            let mut buf = [0u8; 1024];
            let _ = stream.read(&mut buf);
            let body = "{\"status\":\"ok\"}";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nX-Api-Key: {PLANTED_SECRET}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
        }
    });
    (handle, port)
}

#[tokio::main]
async fn main() {
    let mut failures = 0u32;
    let check = |label: &str, cond: bool, failures: &mut u32| {
        println!("  [{}] {}", if cond { "PASS" } else { "FAIL" }, label);
        if !cond {
            *failures += 1;
        }
    };

    println!("== 1. Bundle Intel: chunk_secrets detects the planted secret in sample bundle JS ==");
    let sample_bundle_js = format!(
        "var cfg={{apiKey:\"{PLANTED_SECRET}\",endpoint:\"https://api.example.com\"}};"
    );
    let bundle_findings = chunk_secrets::scan_content("fixture-bundle.js", &sample_bundle_js);
    check(
        "chunk_secrets::scan_content found the planted secret",
        bundle_findings.iter().any(|f| f.snippet.contains(&PLANTED_SECRET[..12])),
        &mut failures,
    );

    println!("== 2. Intercept Proxy: real socket capture of a live request carrying that secret ==");
    let (_fixture_handle, fixture_port) = spawn_fixture_server();
    let proxy_port = intercept_proxy::start_proxy(0)
        .await
        .expect("start_proxy should bind an ephemeral port");
    println!("  fixture target on 127.0.0.1:{fixture_port}, proxy on 127.0.0.1:{proxy_port}");

    let client = reqwest::Client::builder()
        .proxy(reqwest::Proxy::http(format!("http://127.0.0.1:{proxy_port}")).unwrap())
        .timeout(std::time::Duration::from_secs(5))
        .build()
        .expect("build proxied client");

    let fixture_url = format!("http://127.0.0.1:{fixture_port}/");
    let resp = client.get(&fixture_url).send().await;
    check("request through the real proxy to the fixture target succeeded", resp.is_ok(), &mut failures);

    // Give the proxy's background task a moment to finish recording the flow.
    tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    let flows = intercept_proxy::list_flows(10);
    let captured = flows.iter().find(|f| f.url.contains(&fixture_port.to_string()));
    check("Intercept Proxy captured the flow", captured.is_some(), &mut failures);
    let secret_seen_on_wire = captured
        .map(|f| {
            f.resp_headers.iter().any(|(_, v)| v.contains(PLANTED_SECRET))
                || f.resp_body_preview.contains(PLANTED_SECRET)
                || f.req_headers.iter().any(|(_, v)| v.contains(PLANTED_SECRET))
        })
        .unwrap_or(false);
    check("the planted secret is visible in the captured flow", secret_seen_on_wire, &mut failures);

    println!("== 3. Correlation Engine: cross-references the static finding against the live flow ==");
    let mut engine = CorrelationEngine::new();
    engine.ingest_static(StaticFinding {
        id: "fixture-static-1".into(),
        kind: StaticKind::HardcodedSecret,
        value: PLANTED_SECRET.into(),
        location: "fixture-bundle.js".into(),
    });
    if let Some(flow) = captured {
        engine.ingest_network(NetworkEvent {
            id: flow.id.to_string(),
            method: flow.method.clone(),
            url: flow.url.clone(),
            headers: flow.resp_headers.clone(),
            body: flow.resp_body_preview.clone(),
            timestamp_ms: flow.timestamp_ms as i64,
        });
    }
    let findings = engine.findings();
    check(
        "Correlation produced a SecretUsedLive finding from the real flow",
        findings.iter().any(|f| matches!(f.kind, vscode_rust_app_lib::domain::correlation::CorrelationKind::SecretUsedLive)),
        &mut failures,
    );

    intercept_proxy::clear_flows();

    println!();
    if failures == 0 {
        println!("ALL CHECKS PASSED — Bundle Intel -> Proxy -> Correlation pipeline verified against real sockets.");
    } else {
        println!("{failures} CHECK(S) FAILED.");
        std::process::exit(1);
    }
}
