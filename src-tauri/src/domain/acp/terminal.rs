//! Client-side terminals for the ACP `terminal/*` methods. Commands run with the
//! workspace root (or a directory inside it) as cwd; stdout and stderr are
//! merged into one capped buffer.

use super::fs::resolve_in_root;
use std::collections::HashMap;
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::sync::{watch, Notify};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExitInfo {
    pub code: Option<u32>,
    pub signal: Option<String>,
}

#[derive(Default)]
struct Buffer {
    text: String,
    truncated: bool,
}

struct Term {
    buf: Arc<Mutex<Buffer>>,
    exit: watch::Receiver<Option<ExitInfo>>,
    kill: Arc<Notify>,
}

#[derive(Default)]
pub struct Terminals {
    map: Mutex<HashMap<String, Arc<Term>>>,
    next: AtomicU64,
}

/// Appends `chunk`, dropping the oldest bytes (on a char boundary) past `limit`.
fn push_limited(buf: &mut Buffer, chunk: &str, limit: usize) {
    buf.text.push_str(chunk);
    if buf.text.len() > limit {
        let mut cut = buf.text.len() - limit;
        while !buf.text.is_char_boundary(cut) {
            cut += 1;
        }
        buf.text.drain(..cut);
        buf.truncated = true;
    }
}

fn pump(mut src: impl AsyncRead + Unpin + Send + 'static, buf: Arc<Mutex<Buffer>>, limit: usize) {
    tokio::spawn(async move {
        let mut chunk = [0u8; 4096];
        while let Ok(n) = src.read(&mut chunk).await {
            if n == 0 {
                break;
            }
            let s = String::from_utf8_lossy(&chunk[..n]);
            if let Ok(mut b) = buf.lock() {
                push_limited(&mut b, &s, limit);
            }
        }
    });
}

fn exit_info(status: std::io::Result<std::process::ExitStatus>) -> ExitInfo {
    match status {
        Ok(s) => ExitInfo { code: s.code().map(|c| c as u32), signal: signal_name(&s) },
        Err(e) => ExitInfo { code: None, signal: Some(e.to_string()) },
    }
}

#[cfg(unix)]
fn signal_name(s: &std::process::ExitStatus) -> Option<String> {
    use std::os::unix::process::ExitStatusExt;
    s.signal().map(|n| format!("SIG{n}"))
}

#[cfg(not(unix))]
fn signal_name(_: &std::process::ExitStatus) -> Option<String> {
    None
}

impl Terminals {
    pub fn create(
        &self,
        root: &Path,
        command: &str,
        args: &[String],
        env: &[(String, String)],
        cwd: Option<&Path>,
        byte_limit: Option<u64>,
    ) -> Result<String, String> {
        let dir = resolve_in_root(root, cwd.unwrap_or(Path::new(".")))?;
        let mut cmd = tokio::process::Command::new(command);
        cmd.args(args)
            .envs(env.iter().map(|(k, v)| (k, v)))
            .current_dir(dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let mut child = cmd.spawn().map_err(|e| format!("cannot run `{command}`: {e}"))?;

        let limit = byte_limit.map_or(1 << 20, |l| l as usize);
        let buf = Arc::new(Mutex::new(Buffer::default()));
        if let Some(out) = child.stdout.take() {
            pump(out, buf.clone(), limit);
        }
        if let Some(err) = child.stderr.take() {
            pump(err, buf.clone(), limit);
        }

        let (exit_tx, exit_rx) = watch::channel(None);
        let kill = Arc::new(Notify::new());
        let kill_wait = kill.clone();
        tokio::spawn(async move {
            let status = tokio::select! {
                s = child.wait() => s,
                _ = kill_wait.notified() => {
                    let _ = child.kill().await;
                    child.wait().await
                }
            };
            let _ = exit_tx.send(Some(exit_info(status)));
        });

        let id = format!("term-{}", self.next.fetch_add(1, Ordering::Relaxed));
        let term = Arc::new(Term { buf, exit: exit_rx, kill });
        self.map.lock().map_err(|e| e.to_string())?.insert(id.clone(), term);
        Ok(id)
    }

    fn get(&self, id: &str) -> Result<Arc<Term>, String> {
        let map = self.map.lock().map_err(|e| e.to_string())?;
        map.get(id).cloned().ok_or_else(|| format!("unknown terminal {id}"))
    }

    /// Current output, truncation flag, and exit status if finished.
    pub fn output(&self, id: &str) -> Result<(String, bool, Option<ExitInfo>), String> {
        let t = self.get(id)?;
        let b = t.buf.lock().map_err(|e| e.to_string())?;
        let exit = t.exit.borrow().clone();
        Ok((b.text.clone(), b.truncated, exit))
    }

    pub async fn wait_for_exit(&self, id: &str) -> Result<ExitInfo, String> {
        let mut rx = self.get(id)?.exit.clone();
        let done = rx.wait_for(|e| e.is_some()).await.map_err(|e| e.to_string())?;
        Ok(done.clone().unwrap_or_default())
    }

    pub fn kill(&self, id: &str) -> Result<(), String> {
        self.get(id)?.kill.notify_one();
        Ok(())
    }

    /// Kills (if running) and forgets the terminal.
    pub fn release(&self, id: &str) -> Result<(), String> {
        let t = self.get(id)?;
        t.kill.notify_one();
        self.map.lock().map_err(|e| e.to_string())?.remove(id);
        Ok(())
    }
}
