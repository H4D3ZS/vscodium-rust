//! Spawning `llama-server` (the fallback backend).

use super::super::backend::Endpoint;
use super::super::process;
use std::path::PathBuf;
use std::time::{Duration, Instant};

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

pub fn spawn(spec: &ServerSpec) -> Result<Endpoint, String> {
    let port = process::free_port().map_err(|e| e.to_string())?;
    let mut cmd = std::process::Command::new(&spec.exe);
    cmd.args(build_args(spec, port));
    // Shared libraries ship next to the binary in the release archives.
    if let Some(dir) = spec.exe.parent() {
        cmd.current_dir(dir);
    }
    process::spawn(cmd, port)?;
    Ok(Endpoint { port })
}

/// Wait until `/health` answers 200 (the model is loaded) or `timeout` passes.
pub async fn wait_healthy(server: &Endpoint, timeout: Duration) -> Result<(), String> {
    let client = reqwest::Client::new();
    let url = format!("{}/health", server.root_url());
    let started = Instant::now();
    while started.elapsed() < timeout {
        if process::exited(server.port) {
            return Err(format!("llama-server exited during startup:\n{}", process::log_tail(server.port)));
        }
        let ok = client.get(&url).timeout(Duration::from_secs(2)).send().await.map(|r| r.status().is_success());
        if ok.unwrap_or(false) {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    Err(format!("llama-server did not become healthy in {}s:\n{}", timeout.as_secs(), process::log_tail(server.port)))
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
    fn urls() {
        let s = Endpoint { port: 8123 };
        assert_eq!(s.root_url(), "http://127.0.0.1:8123");
        assert_eq!(s.base_url(), "http://127.0.0.1:8123/v1");
    }
}
