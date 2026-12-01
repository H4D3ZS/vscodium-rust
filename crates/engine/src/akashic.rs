//! Akashic offline-knowledge sidecar.
//!
//! Spawns `tools/akashic-proxy/akashic_proxy.py`, an OpenAI-compatible proxy
//! that runs the Mojo `dkb` search over the local `.dkb` packs and injects the
//! hits before the last user turn. It sits between the kortex retrieval proxy
//! and the model backend:
//!
//!   IDE → :1536 kortex retrieval → :8891 akashic → backend
//!
//! Optional: if Python, the `dkb` binary or the packs are missing, callers keep
//! talking to the backend directly. Config (all optional):
//!   AKASHIC_DIR          dir holding `dkb` + `packs/` (default `~/.akashic`)
//!   AKASHIC_PROXY_SCRIPT path to akashic_proxy.py
//!   AKASHIC_PYTHON       python interpreter (default `python3`)
//!   AKASHIC_DISABLE      set to skip Akashic entirely

use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::Duration;

const PORT: u16 = 8891;
static CHILD: Mutex<Option<Child>> = Mutex::new(None);

fn akashic_dir() -> Option<PathBuf> {
    let dir = std::env::var_os("AKASHIC_DIR")
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|h| h.join(".akashic")))?;
    (dir.join("dkb").is_file() && dir.join("packs").is_dir()).then_some(dir)
}

fn proxy_script() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(p) = std::env::var_os("AKASHIC_PROXY_SCRIPT") {
        candidates.push(PathBuf::from(p));
    }
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.to_path_buf())) {
        candidates.push(dir.join("akashic_proxy.py"));
    }
    candidates.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tools/akashic-proxy/akashic_proxy.py"));
    candidates.into_iter().find(|p| p.is_file())
}

fn port_open() -> bool {
    let addr = SocketAddr::from(([127, 0, 0, 1], PORT));
    TcpStream::connect_timeout(&addr, Duration::from_millis(150)).is_ok()
}

/// Start the Akashic proxy in front of `upstream` (a backend root URL, no
/// `/v1`). Returns the proxy root URL to use as the new upstream, or `None`
/// when Akashic is unavailable.
pub async fn ensure_running(upstream: &str) -> Option<String> {
    if std::env::var_os("AKASHIC_DISABLE").is_some() {
        return None;
    }
    let url = format!("http://127.0.0.1:{PORT}");
    if CHILD.lock().unwrap().is_some() && port_open() {
        return Some(url);
    }
    if port_open() {
        // Something else owns :8891 (e.g. a manually started proxy) — we can't
        // know which upstream it forwards to, so don't route through it.
        eprintln!("[akashic] :{PORT} is taken by another process; skipping Akashic");
        return None;
    }
    let dir = akashic_dir()?;
    let script = proxy_script()?;
    let python = std::env::var("AKASHIC_PYTHON").unwrap_or_else(|_| "python3".into());
    let child = Command::new(python)
        .arg(&script)
        .args(["--port", &PORT.to_string(), "--upstream", upstream.trim_end_matches('/')])
        .arg("--dkb")
        .arg(dir.join("dkb"))
        .arg("--packs")
        .arg(dir.join("packs"))
        .arg("--exit-with-parent")
        .stdin(Stdio::null())
        .spawn()
        .map_err(|e| eprintln!("[akashic] failed to spawn proxy: {e}"))
        .ok()?;
    *CHILD.lock().unwrap() = Some(child);

    for _ in 0..30 {
        if port_open() {
            println!("[akashic] proxy up on {url} -> {upstream}");
            return Some(url);
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    eprintln!("[akashic] proxy did not come up within 3s; skipping");
    stop();
    None
}

/// Route the local backend (`LEMONADE_URL`) through Akashic for the whole
/// process. Call once at startup, before any AI state reads the env var.
pub fn route_local_backend() {
    let raw = std::env::var("LEMONADE_URL").unwrap_or_else(|_| "http://127.0.0.1:13305".into());
    let raw = raw.trim_end_matches('/');
    let (root, suffix) = match raw.strip_suffix("/v1") {
        Some(root) => (root, "/v1"),
        None => (raw, ""),
    };
    let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else {
        return;
    };
    if let Some(url) = rt.block_on(ensure_running(root)) {
        std::env::set_var("LEMONADE_URL", format!("{url}{suffix}"));
    }
}

/// Kill the sidecar if we started it.
pub fn stop() {
    if let Some(mut child) = CHILD.lock().unwrap().take() {
        let _ = child.kill();
        let _ = child.wait();
    }
}
