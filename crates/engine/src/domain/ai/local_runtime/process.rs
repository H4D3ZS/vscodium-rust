//! Child-process registry shared by every backend.
//!
//! Children are tracked process-wide so [`stop_all`] (called on exit) can reap
//! them, and their pids are written to a file so a server orphaned by a crash
//! is killed at the next start instead of squatting on gigabytes of RAM.

use super::paths;
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;

static CHILDREN: Mutex<Option<HashMap<u16, Child>>> = Mutex::new(None);

pub fn free_port() -> std::io::Result<u16> {
    Ok(std::net::TcpListener::bind("127.0.0.1:0")?.local_addr()?.port())
}

/// `preferred` when nothing listens on it, else any free port.
pub fn port_or_free(preferred: u16) -> std::io::Result<u16> {
    match std::net::TcpListener::bind(("127.0.0.1", preferred)) {
        Ok(_) => Ok(preferred),
        Err(_) => free_port(),
    }
}

fn pid_file() -> PathBuf {
    paths::runtime_dir().join("servers.pid")
}

fn log_path(port: u16) -> PathBuf {
    paths::runtime_dir().join(format!("server-{port}.log"))
}

/// Kill servers left behind by a previous run that did not exit cleanly.
pub fn reap_stale() {
    let Ok(text) = std::fs::read_to_string(pid_file()) else { return };
    let mut sys = sysinfo::System::new();
    sys.refresh_processes();
    for pid in text.lines().filter_map(|l| l.trim().parse::<u32>().ok()) {
        if let Some(p) = sys.process(sysinfo::Pid::from_u32(pid)) {
            let name = p.name().to_lowercase();
            if name.contains("llama-server") || name.contains("lemond") {
                p.kill();
            }
        }
    }
    let _ = std::fs::remove_file(pid_file());
}

/// Spawn `cmd` with output going to a per-port log, and track it.
pub fn spawn(mut cmd: Command, port: u16) -> Result<(), String> {
    std::fs::create_dir_all(paths::runtime_dir()).map_err(|e| e.to_string())?;
    let log = std::fs::File::create(log_path(port)).map_err(|e| e.to_string())?;
    cmd.stdin(Stdio::null()).stdout(log.try_clone().map_err(|e| e.to_string())?).stderr(log);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let child = cmd.spawn().map_err(|e| format!("cannot start {:?}: {e}", cmd.get_program()))?;
    let mut pids = std::fs::read_to_string(pid_file()).unwrap_or_default();
    pids.push_str(&format!("{}\n", child.id()));
    let _ = std::fs::write(pid_file(), pids);
    CHILDREN.lock().unwrap().get_or_insert_with(HashMap::new).insert(port, child);
    Ok(())
}

pub fn log_tail(port: u16) -> String {
    let text = std::fs::read_to_string(log_path(port)).unwrap_or_default();
    text.lines().rev().take(6).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n")
}

/// Has the child on `port` exited (or was it never started)?
pub fn exited(port: u16) -> bool {
    let mut g = CHILDREN.lock().unwrap();
    match g.as_mut().and_then(|m| m.get_mut(&port)) {
        Some(c) => c.try_wait().ok().flatten().is_some(),
        None => true,
    }
}

pub fn running(port: u16) -> bool {
    !exited(port)
}

pub fn stop(port: u16) {
    if let Some(mut c) = CHILDREN.lock().unwrap().as_mut().and_then(|m| m.remove(&port)) {
        let _ = c.kill();
        let _ = c.wait();
    }
}

/// Stop every child this process started. Call on application exit.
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

    #[test]
    fn free_port_is_bindable_and_preferred_port_is_honoured_when_free() {
        let p = free_port().unwrap();
        assert!(std::net::TcpListener::bind(("127.0.0.1", p)).is_ok());
        // Parallel tests may grab a just-freed port between our check and the
        // call, so retry with fresh ports: a port that is free must be honoured.
        let honoured = (0..20).any(|_| {
            let q = free_port().unwrap();
            port_or_free(q).unwrap() == q
        });
        assert!(honoured, "a free preferred port was never honoured");
        let held = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let busy = held.local_addr().unwrap().port();
        assert_ne!(port_or_free(busy).unwrap(), busy);
    }
}
