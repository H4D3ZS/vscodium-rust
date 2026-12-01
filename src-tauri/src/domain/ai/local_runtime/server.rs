//! Spawning and supervising `llama-server`.
//!
//! Children are tracked in a process-wide registry so [`stop_all`] (called on
//! exit) can reap them, and their pids are written to a file so a server
//! orphaned by a crash is killed at the next start instead of squatting on
//! gigabytes of RAM.

use super::paths;
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

static CHILDREN: Mutex<Option<HashMap<u16, Child>>> = Mutex::new(None);

#[derive(Debug, Clone)]
pub struct ServerSpec {
    pub exe: PathBuf,
    pub model: PathBuf,
    /// Model id reported by `/v1/models`.
    pub alias: String,
    pub ctx: u64,
    /// `Some(n)` passes `-ngl n`; `None` keeps the model on the CPU.
    pub gpu_layers: Option<u32>,
    pub embedding: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct RunningServer {
    pub port: u16,
}

impl RunningServer {
    pub fn root_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }
    /// OpenAI-compatible base URL.
    pub fn base_url(&self) -> String {
        format!("{}/v1", self.root_url())
    }
}

/// Command-line arguments for `spec` on `port`. Pure, so it is unit-tested.
pub fn build_args(spec: &ServerSpec, port: u16) -> Vec<String> {
    let mut a: Vec<String> = vec![
        "-m".into(),
        spec.model.to_string_lossy().into_owned(),
        "--host".into(),
        "127.0.0.1".into(),
        "--port".into(),
        port.to_string(),
        "-c".into(),
        spec.ctx.to_string(),
        "--alias".into(),
        spec.alias.clone(),
    ];
    if let Some(n) = spec.gpu_layers {
        a.extend(["-ngl".into(), n.to_string()]);
    }
    if spec.embedding {
        // Embedding inputs are processed in one physical batch.
        a.extend(["--embeddings".into(), "-b".into(), spec.ctx.to_string(), "-ub".into(), spec.ctx.to_string()]);
    } else {
        a.push("--jinja".into());
    }
    a
}

pub fn free_port() -> std::io::Result<u16> {
    Ok(std::net::TcpListener::bind("127.0.0.1:0")?.local_addr()?.port())
}

fn pid_file() -> PathBuf {
    paths::runtime_dir().join("servers.pid")
}

/// Kill servers left behind by a previous run that did not exit cleanly.
pub fn reap_stale() {
    let Ok(text) = std::fs::read_to_string(pid_file()) else { return };
    let mut sys = sysinfo::System::new();
    sys.refresh_processes();
    for pid in text.lines().filter_map(|l| l.trim().parse::<u32>().ok()) {
        if let Some(p) = sys.process(sysinfo::Pid::from_u32(pid)) {
            if p.name().to_lowercase().contains("llama-server") {
                p.kill();
            }
        }
    }
    let _ = std::fs::remove_file(pid_file());
}

pub fn spawn(spec: &ServerSpec) -> Result<RunningServer, String> {
    let port = free_port().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(paths::runtime_dir()).map_err(|e| e.to_string())?;
    let log = std::fs::File::create(paths::runtime_dir().join(format!("llama-server-{port}.log")))
        .map_err(|e| e.to_string())?;
    let mut cmd = Command::new(&spec.exe);
    cmd.args(build_args(spec, port))
        .stdin(Stdio::null())
        .stdout(log.try_clone().map_err(|e| e.to_string())?)
        .stderr(log);
    // Shared libraries ship next to the binary in the release archives.
    if let Some(dir) = spec.exe.parent() {
        cmd.current_dir(dir);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let child = cmd.spawn().map_err(|e| format!("cannot start {}: {e}", spec.exe.display()))?;
    let mut pids = std::fs::read_to_string(pid_file()).unwrap_or_default();
    pids.push_str(&format!("{}\n", child.id()));
    let _ = std::fs::write(pid_file(), pids);
    CHILDREN.lock().unwrap().get_or_insert_with(HashMap::new).insert(port, child);
    Ok(RunningServer { port })
}

fn log_tail(port: u16) -> String {
    let text = std::fs::read_to_string(paths::runtime_dir().join(format!("llama-server-{port}.log"))).unwrap_or_default();
    text.lines().rev().take(6).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n")
}

fn exited(port: u16) -> bool {
    let mut g = CHILDREN.lock().unwrap();
    match g.as_mut().and_then(|m| m.get_mut(&port)) {
        Some(c) => c.try_wait().ok().flatten().is_some(),
        None => true,
    }
}

/// Wait until `/health` answers 200 (the model is loaded) or `timeout` passes.
pub async fn wait_healthy(server: &RunningServer, timeout: Duration) -> Result<(), String> {
    let client = reqwest::Client::new();
    let url = format!("{}/health", server.root_url());
    let started = Instant::now();
    while started.elapsed() < timeout {
        if exited(server.port) {
            return Err(format!("llama-server exited during startup:\n{}", log_tail(server.port)));
        }
        let ok = client.get(&url).timeout(Duration::from_secs(2)).send().await.map(|r| r.status().is_success());
        if ok.unwrap_or(false) {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    Err(format!("llama-server did not become healthy in {}s:\n{}", timeout.as_secs(), log_tail(server.port)))
}

pub fn stop(server: &RunningServer) {
    if let Some(mut c) = CHILDREN.lock().unwrap().as_mut().and_then(|m| m.remove(&server.port)) {
        let _ = c.kill();
        let _ = c.wait();
    }
}

/// Stop every server this process started. Call on application exit.
pub fn stop_all() {
    let children = CHILDREN.lock().unwrap().take().unwrap_or_default();
    for (_, mut c) in children {
        let _ = c.kill();
        let _ = c.wait();
    }
    let _ = std::fs::remove_file(pid_file());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(embedding: bool, ngl: Option<u32>) -> ServerSpec {
        ServerSpec {
            exe: "llama-server".into(),
            model: "/m/a.gguf".into(),
            alias: "a".into(),
            ctx: 8192,
            gpu_layers: ngl,
            embedding,
        }
    }

    #[test]
    fn chat_args_bind_loopback_only_with_ctx_and_alias() {
        let a = build_args(&spec(false, Some(99)), 5555);
        let s = a.join(" ");
        assert!(s.contains("--host 127.0.0.1 --port 5555"), "{s}");
        assert!(s.contains("-c 8192") && s.contains("--alias a") && s.contains("-ngl 99"));
        assert!(a.contains(&"--jinja".to_string()) && !a.contains(&"--embeddings".to_string()));
    }

    #[test]
    fn embedding_args_and_cpu_only() {
        let a = build_args(&spec(true, None), 1);
        assert!(a.contains(&"--embeddings".to_string()) && !a.contains(&"-ngl".to_string()));
        assert!(!a.contains(&"--jinja".to_string()));
    }

    #[test]
    fn free_port_is_bindable() {
        let p = free_port().unwrap();
        assert!(std::net::TcpListener::bind(("127.0.0.1", p)).is_ok());
    }

    #[test]
    fn urls() {
        let s = RunningServer { port: 8123 };
        assert_eq!(s.root_url(), "http://127.0.0.1:8123");
        assert_eq!(s.base_url(), "http://127.0.0.1:8123/v1");
    }
}
