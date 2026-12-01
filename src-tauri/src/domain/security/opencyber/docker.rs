//! Read-only Docker detection with remediation text. Never pulls or starts.

use super::preset::CONTAINER;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const IMAGE: &str = "ghcr.io/mitkox/opencyber:1.0.0-beta.1";
const PROBE_TIMEOUT: Duration = Duration::from_secs(8);

pub const PLATFORM_NOTE: &str = "Needs Docker. The image is linux/amd64 only: on Apple \
    Silicon it runs under x86-64 emulation (enable Rosetta in Docker Desktop), so scans \
    are slower and some raw-socket or hardware tools may not work.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContainerStatus {
    DockerMissing,
    DaemonUnavailable(String),
    ContainerMissing,
    Stopped,
    Running,
}

impl ContainerStatus {
    pub fn label(&self) -> &'static str {
        match self {
            Self::DockerMissing => "Docker not installed",
            Self::DaemonUnavailable(_) => "Docker daemon unavailable",
            Self::ContainerMissing => "Container not created",
            Self::Stopped => "Container stopped",
            Self::Running => "Container running",
        }
    }

    /// What the user should do next (commands follow the upstream README).
    pub fn remediation(&self) -> String {
        match self {
            Self::DockerMissing => "Install Docker Desktop (or Docker Engine), start it, \
                then press Refresh."
                .into(),
            Self::DaemonUnavailable(why) => {
                format!("Start Docker, then press Refresh. Docker said: {why}")
            }
            Self::ContainerMissing => format!(
                "Run these yourself (the IDE never pulls images):\n\
                 docker pull --platform linux/amd64 {IMAGE}\n\
                 git clone https://github.com/mitkox/opencyber && cd opencyber\n\
                 bash scripts/opencyber-run.sh --profile software --image {IMAGE} \
                 --name {CONTAINER} --volume {CONTAINER}\n\
                 (`--profile software` has network access; upstream's `blue-team --offline` \
                 profile has none.)"
            ),
            Self::Stopped => format!("docker start {CONTAINER}"),
            Self::Running => format!(
                "Health checks:\n\
                 docker exec {CONTAINER} opencyber-doctor --json\n\
                 docker exec -e OPENCYBER_STRICT_CATALOG=1 {CONTAINER} opencyber-mcp --self-test"
            ),
        }
    }
}

/// `docker`, also searched where GUI apps launched outside a shell miss it.
pub fn docker_binary() -> Option<PathBuf> {
    crate::domain::services::runtime_env::resolve_tool(&["docker"], None).or_else(|| {
        ["/usr/local/bin/docker", "/opt/homebrew/bin/docker"]
            .iter()
            .map(PathBuf::from)
            .find(|p| p.is_file())
    })
}

/// Interprets `docker container inspect -f {{.State.Running}} <name>`.
pub fn classify(success: bool, stdout: &str, stderr: &str) -> ContainerStatus {
    if success {
        return match stdout.trim() {
            "true" => ContainerStatus::Running,
            _ => ContainerStatus::Stopped,
        };
    }
    if stderr.to_ascii_lowercase().contains("no such") {
        // "No such container" — but a missing socket says "no such file".
        if !stderr.contains("no such file") {
            return ContainerStatus::ContainerMissing;
        }
    }
    ContainerStatus::DaemonUnavailable(stderr.trim().chars().take(300).collect())
}

/// Blocking; call off the UI thread.
pub fn probe() -> ContainerStatus {
    let Some(docker) = docker_binary() else {
        return ContainerStatus::DockerMissing;
    };
    let spawned = Command::new(docker)
        .args([
            "container",
            "inspect",
            "-f",
            "{{.State.Running}}",
            CONTAINER,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let mut child = match spawned {
        Ok(child) => child,
        Err(e) => return ContainerStatus::DaemonUnavailable(e.to_string()),
    };
    let deadline = Instant::now() + PROBE_TIMEOUT;
    while matches!(child.try_wait(), Ok(None)) {
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return ContainerStatus::DaemonUnavailable("`docker` did not answer".into());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    match child.wait_with_output() {
        Ok(out) => classify(
            out.status.success(),
            &String::from_utf8_lossy(&out.stdout),
            &String::from_utf8_lossy(&out.stderr),
        ),
        Err(e) => ContainerStatus::DaemonUnavailable(e.to_string()),
    }
}
