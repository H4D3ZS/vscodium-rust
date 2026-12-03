use super::*;

pub(super) fn short_err(s: &str) -> String {
    s.chars().take(140).collect()
}

// ─── Burp-style API interception proxy ────────────────────────────────────
// Thin wiring to the crate's in-process `intercept_proxy` domain (plain-HTTP
// capture + HTTPS CONNECT metadata, flow ring buffer, replay). The accept loop
// needs a live tokio runtime, so start/stop own a dedicated pump thread.

pub(super) fn proxy_push(msg: String) {
    if let Ok(mut a) = get_apex_state().lock() {
        a.intercept_notice = short_err(&msg);
        a.jb_console.push(msg);
    }
}

pub fn proxy_start(port: u16) {
    use ::engine::domain::security::intercept_proxy;
    if intercept_proxy::status().running {
        proxy_push("[proxy] already running".to_string());
        return;
    }
    std::thread::spawn(move || {
        let rt = match tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .worker_threads(2)
            .build()
        {
            Ok(r) => r,
            Err(e) => {
                proxy_push(format!("[proxy] runtime error: {e}"));
                return;
            }
        };
        let workspace = std::env::current_dir().unwrap_or_default();
        let bound = rt.block_on(intercept_proxy::start_proxy(port, workspace));
        match bound {
            Ok(p) => {
                if let Ok(mut a) = get_apex_state().lock() {
                    a.intercept_running = true;
                    a.intercept_port = p;
                }
                proxy_push(format!("[proxy] listening on http://127.0.0.1:{p}"));
            }
            Err(e) => proxy_push(format!("[proxy] start failed: {e}")),
        }
        while intercept_proxy::status().running {
            std::thread::sleep(std::time::Duration::from_millis(400));
        }
    });
}

pub fn proxy_stop() {
    use ::engine::domain::security::intercept_proxy;
    if !intercept_proxy::status().running {
        proxy_push("[proxy] not running".to_string());
        return;
    }
    intercept_proxy::stop_proxy();
    if let Ok(mut a) = get_apex_state().lock() {
        a.intercept_running = false;
    }
    proxy_push("[proxy] stopped".to_string());
}

pub fn proxy_clear() {
    use ::engine::domain::security::intercept_proxy;
    let n = intercept_proxy::status().flow_count;
    intercept_proxy::clear_flows();
    proxy_push(format!("[proxy] cleared {n} captured flows"));
}

pub fn proxy_replay(id: u64) {
    use ::engine::domain::security::intercept_proxy;
    std::thread::spawn(move || {
        let rt = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(r) => r,
            Err(e) => {
                proxy_push(format!("[proxy] runtime error: {e}"));
                return;
            }
        };
        match rt.block_on(intercept_proxy::replay_flow(id)) {
            Ok(res) => {
                let status = res.get("status").and_then(|s| s.as_u64()).unwrap_or(0);
                let ms = res.get("duration_ms").and_then(|d| d.as_u64()).unwrap_or(0);
                let body = res
                    .get("body_preview")
                    .and_then(|b| b.as_str())
                    .unwrap_or("");
                proxy_push(format!(
                    "[proxy] replay flow #{id}: HTTP {status} in {ms}ms, response: {}",
                    short_body(body)
                ));
            }
            Err(e) => proxy_push(format!(
                "[proxy] replay flow #{id} failed: {}",
                short_err(&e)
            )),
        }
    });
}

pub(super) fn short_body(s: &str) -> String {
    let first_line = s.lines().next().unwrap_or("");
    first_line.chars().take(160).collect()
}
/// Best-effort LAN IP for the "point your device at the proxy" pairing hint.
/// Uses a UDP connect (routing-table only, no packets are sent). Cached to prevent per-frame overhead.
pub(super) fn lan_ip() -> Option<std::net::IpAddr> {
    static CACHED_LAN_IP: std::sync::OnceLock<Option<std::net::IpAddr>> =
        std::sync::OnceLock::new();
    *CACHED_LAN_IP.get_or_init(|| {
        let sock = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
        sock.connect("8.8.8.8:80").ok()?;
        sock.local_addr().ok().map(|a| a.ip())
    })
}
