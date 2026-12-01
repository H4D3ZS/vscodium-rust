use crate::panels::proc_guard::Backoff;
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

static SUPERVISOR_RUNNING: AtomicBool = AtomicBool::new(false);

pub fn is_port_open(port: u16) -> bool {
    let addr_str = format!("127.0.0.1:{}", port);
    if let Ok(addr) = addr_str.parse::<SocketAddr>() {
        TcpStream::connect_timeout(&addr, Duration::from_millis(250)).is_ok()
    } else {
        false
    }
}

fn find_workspace_root() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            if parent.join("frida_touch_server.py").exists() {
                return parent.to_path_buf();
            }
            if let Some(grand) = parent.parent() {
                if grand.join("frida_touch_server.py").exists() {
                    return grand.to_path_buf();
                }
                if let Some(g2) = grand.parent() {
                    if g2.join("frida_touch_server.py").exists() {
                        return g2.to_path_buf();
                    }
                }
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        if cwd.join("frida_touch_server.py").exists() {
            return cwd;
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

const TICK: Duration = Duration::from_secs(4);
const MAX_RETRY_DELAY: Duration = Duration::from_secs(300);

/// One supervised helper: at most one live child, restarted with backoff.
struct Daemon {
    child: Option<Child>,
    backoff: Backoff,
    retry_at: Instant,
}

impl Daemon {
    fn new() -> Self {
        Self { child: None, backoff: Backoff::new(TICK, MAX_RETRY_DELAY), retry_at: Instant::now() }
    }

    fn tick(&mut self, now: Instant, port_open: bool, spawn: impl FnOnce() -> Option<Child>) {
        if port_open {
            self.backoff.reset();
        }
        if let Some(child) = self.child.as_mut() {
            // Slow to bind or already serving: either way, never start a second one.
            if matches!(child.try_wait(), Ok(None)) {
                return;
            }
            // `try_wait` reaped it.
            self.child = None;
            self.retry_at = now + self.backoff.next_delay();
        }
        if port_open || now < self.retry_at {
            return;
        }
        self.child = spawn();
        if self.child.is_none() {
            self.retry_at = now + self.backoff.next_delay();
        }
    }
}

fn spawn_quiet(mut cmd: Command, dir: &Path) -> Option<Child> {
    cmd.current_dir(dir);
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd.spawn().ok()
}

fn spawn_script(ws: &Path, name: &str) -> Option<Child> {
    let script = ws.join(name);
    if !script.exists() {
        return None;
    }
    let mut cmd = Command::new(crate::panels::resolve_python_cmd());
    cmd.args(["-u", script.to_string_lossy().as_ref()]);
    spawn_quiet(cmd, ws)
}

fn spawn_tunnel(ws: &Path, go_ios: Option<&Path>, udid: &str) -> Option<Child> {
    let mut cmd = Command::new(go_ios?);
    cmd.args(["tunnel", "start", "--userspace"]);
    if !udid.is_empty() && udid != "auto" {
        cmd.args(["--udid", udid]);
    }
    spawn_quiet(cmd, ws)
}

pub fn start_auto_daemon_supervisor(udid: String) {
    if SUPERVISOR_RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }

    std::thread::spawn(move || {
        let ws = find_workspace_root();
        let go_ios = vscode_rust_app::domain::sentinel::jbops::go_ios_path();
        let (mut frida, mut tunnel, mut tss) = (Daemon::new(), Daemon::new(), Daemon::new());

        loop {
            let now = Instant::now();
            // 1. Frida Touch Server (Port 8105)
            frida.tick(now, is_port_open(8105), || spawn_script(&ws, "frida_touch_server.py"));
            // 2. go-ios Userspace Tunnel (Port 60105)
            tunnel.tick(now, is_port_open(60105), || spawn_tunnel(&ws, go_ios.as_deref(), &udid));
            // 3. Apple TSS Proxy (Port 816)
            tss.tick(now, is_port_open(816), || spawn_script(&ws, "tss_proxy.py"));

            std::thread::sleep(TICK);
        }
    });
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn shell(script: &str) -> Option<Child> {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", script]);
        spawn_quiet(cmd, Path::new("."))
    }

    #[test]
    fn a_live_child_is_never_duplicated() {
        let mut daemon = Daemon::new();
        let mut spawns = 0;
        for i in 0..5 {
            daemon.tick(Instant::now() + TICK * i, false, || {
                spawns += 1;
                shell("sleep 30")
            });
        }
        assert_eq!(spawns, 1);
        crate::panels::proc_guard::kill_and_reap(daemon.child.take().unwrap());
    }

    #[test]
    fn a_crashing_child_is_reaped_and_retried_with_backoff() {
        let mut daemon = Daemon::new();
        let start = Instant::now();
        let mut spawned_at = Vec::new();
        // 60 supervisor ticks (4 minutes of simulated time).
        for i in 0..60 {
            if let Some(child) = daemon.child.as_mut() {
                child.wait().unwrap();
            }
            daemon.tick(start + TICK * i, false, || {
                spawned_at.push(i);
                shell("exit 1")
            });
        }
        // Delays of 4, 8, 16, 32, 64 s between an exit and the next spawn.
        assert_eq!(spawned_at, [0, 2, 5, 10, 19, 36]);
    }
}
