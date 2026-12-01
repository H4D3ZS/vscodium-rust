//! One extension = one sandboxed child process, spoken to over its pipes.
//! Handles the version handshake, per-request timeouts, and crash isolation
//! (restart with exponential backoff, disable after `max_crashes`).

use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use extension_protocol::{read_frame, write_frame, Call, Frame, Reply, PROTOCOL_VERSION};

use crate::gate::Gate;
use crate::sandbox::{Level, Policy, Sandbox};

#[derive(Clone, Copy, Debug)]
pub struct ProcConfig {
    pub request_timeout: Duration,
    pub max_crashes: u32,
    pub base_backoff: Duration,
    /// The user explicitly allowed running without an OS sandbox.
    pub allow_unsandboxed: bool,
}

impl Default for ProcConfig {
    fn default() -> Self {
        Self {
            request_timeout: Duration::from_secs(5),
            max_crashes: 3,
            base_backoff: Duration::from_millis(250),
            allow_unsandboxed: false,
        }
    }
}

type Pending = Arc<Mutex<HashMap<u64, Sender<Reply>>>>;

struct Conn {
    child: Child,
    stdin: Arc<Mutex<ChildStdin>>,
    pending: Pending,
    alive: Arc<AtomicBool>,
    next_id: u64,
}

#[derive(Default)]
struct Inner {
    conn: Option<Conn>,
    crashes: u32,
    last_crash: Option<Instant>,
    disabled: bool,
}

pub struct ExtensionProcess {
    bin: PathBuf,
    cfg: ProcConfig,
    sandbox: Box<dyn Sandbox>,
    gate: Arc<Gate>,
    stderr_tail: Arc<Mutex<VecDeque<String>>>,
    inner: Mutex<Inner>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn reader(mut out: ChildStdout, gate: Arc<Gate>, stdin: Arc<Mutex<ChildStdin>>, pending: Pending, alive: Arc<AtomicBool>, hello: Sender<Result<(), String>>) {
    let write = |f: Frame| write_frame(&mut *lock(&stdin), &f);
    match read_frame(&mut out) {
        Ok(Frame::Hello { version }) if version == PROTOCOL_VERSION => {
            let _ = write(Frame::Welcome { version: PROTOCOL_VERSION });
            let _ = hello.send(Ok(()));
        }
        Ok(Frame::Hello { version }) => {
            let reason = format!("protocol version mismatch: extension speaks {version}, IDE speaks {PROTOCOL_VERSION}");
            let _ = write(Frame::Reject { reason: reason.clone() });
            let _ = hello.send(Err(reason));
            alive.store(false, Ordering::SeqCst);
            return;
        }
        _ => {
            let _ = hello.send(Err("extension did not start with a valid Hello frame".into()));
            alive.store(false, Ordering::SeqCst);
            return;
        }
    }
    while let Ok(frame) = read_frame(&mut out) {
        match frame {
            Frame::Res { id, reply } => {
                if let Some(tx) = lock(&pending).remove(&id) {
                    let _ = tx.send(reply);
                }
            }
            Frame::Req { id, call } => {
                let reply = gate.handle(call);
                if write(Frame::Res { id, reply }).is_err() {
                    break;
                }
            }
            _ => {}
        }
    }
    alive.store(false, Ordering::SeqCst);
    lock(&pending).clear(); // wakes waiting callers with "disconnected"
}

impl ExtensionProcess {
    pub fn new(bin: PathBuf, gate: Arc<Gate>, cfg: ProcConfig, sandbox: Box<dyn Sandbox>) -> Self {
        Self { bin, cfg, sandbox, gate, stderr_tail: Arc::default(), inner: Mutex::default() }
    }

    pub fn crashes(&self) -> u32 {
        lock(&self.inner).crashes
    }

    pub fn is_disabled(&self) -> bool {
        lock(&self.inner).disabled
    }

    /// Last lines the extension wrote to stderr (for error messages).
    pub fn stderr_tail(&self) -> String {
        lock(&self.stderr_tail).iter().cloned().collect::<Vec<_>>().join("\n")
    }

    /// Starts the process if needed and runs `activate`.
    pub fn start(&self) -> Result<(), String> {
        match self.request(Call::Activate)? {
            Reply::Err(e) => Err(format!("activate failed: {e}")),
            _ => Ok(()),
        }
    }

    /// Sends a request and waits for the reply, restarting a crashed process first.
    pub fn request(&self, call: Call) -> Result<Reply, String> {
        let mut inner = lock(&self.inner);
        let fresh = self.ensure(&mut inner)?;
        if fresh && call != Call::Activate {
            if let Reply::Err(e) = self.send(&mut inner, Call::Activate)? {
                return Err(format!("activate failed after restart: {e}"));
            }
        }
        self.send(&mut inner, call)
    }

    fn crash(&self, inner: &mut Inner) {
        if let Some(mut c) = inner.conn.take() {
            let _ = c.child.kill();
            let _ = c.child.wait();
        }
        inner.crashes += 1;
        inner.last_crash = Some(Instant::now());
        if inner.crashes >= self.cfg.max_crashes {
            inner.disabled = true;
        }
    }

    /// Ensures a live connection. Returns true when a new process was started.
    fn ensure(&self, inner: &mut Inner) -> Result<bool, String> {
        if inner.disabled {
            return Err(format!("disabled after {} crashes", inner.crashes));
        }
        if inner.conn.as_ref().is_some_and(|c| !c.alive.load(Ordering::SeqCst)) {
            self.crash(inner);
            if inner.disabled {
                return Err(format!("disabled after {} crashes: {}", inner.crashes, self.stderr_tail()));
            }
        }
        if inner.conn.is_some() {
            return Ok(false);
        }
        if let Some(t) = inner.last_crash {
            let wait = self.cfg.base_backoff * 2u32.saturating_pow(inner.crashes.saturating_sub(1));
            if t.elapsed() < wait {
                return Err(format!("restarting after a crash, retry in {} ms", (wait - t.elapsed()).as_millis()));
            }
        }
        match self.spawn() {
            Ok(c) => {
                inner.conn = Some(c);
                Ok(true)
            }
            Err(e) => {
                self.crash(inner);
                Err(e)
            }
        }
    }

    fn spawn(&self) -> Result<Conn, String> {
        let exec_dir = self.bin.parent().ok_or("bad binary path")?;
        let mut cmd = match (self.sandbox.level(), self.cfg.allow_unsandboxed) {
            (Level::Enforced, _) => self.sandbox.command(&self.bin, &Policy::for_extension(exec_dir))?,
            (Level::Unavailable, true) => std::process::Command::new(&self.bin),
            (Level::Unavailable, false) => {
                return Err(format!("{} is unavailable; the user must allow running unsandboxed", self.sandbox.name()))
            }
        };
        cmd.env_clear().current_dir(exec_dir).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = cmd.spawn().map_err(|e| format!("cannot start extension: {e}"))?;
        let (stdin, stdout, stderr) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
        let (Some(stdin), Some(stdout), Some(stderr)) = (stdin, stdout, stderr) else {
            let _ = child.kill();
            return Err("cannot attach to extension pipes".into());
        };
        let tail = self.stderr_tail.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                let mut t = lock(&tail);
                if t.len() >= 20 {
                    t.pop_front();
                }
                t.push_back(line.chars().take(500).collect());
            }
        });
        let (stdin, pending, alive) = (Arc::new(Mutex::new(stdin)), Pending::default(), Arc::new(AtomicBool::new(true)));
        let (hello_tx, hello_rx) = channel();
        {
            let (g, s, p, a) = (self.gate.clone(), stdin.clone(), pending.clone(), alive.clone());
            std::thread::spawn(move || reader(stdout, g, s, p, a, hello_tx));
        }
        {
            let mut o = lock(&self.gate.outputs);
            o.commands.clear();
            o.status_items.clear();
            o.diagnostics.clear();
        }
        let hello = hello_rx.recv_timeout(self.cfg.request_timeout).map_err(|_| "extension did not complete the handshake in time".to_string());
        match hello.and_then(|r| r) {
            Ok(()) => Ok(Conn { child, stdin, pending, alive, next_id: 1 }),
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                Err(e)
            }
        }
    }

    fn send(&self, inner: &mut Inner, call: Call) -> Result<Reply, String> {
        let conn = inner.conn.as_mut().ok_or("not running")?;
        let id = conn.next_id;
        conn.next_id += 1;
        let (tx, rx) = channel();
        lock(&conn.pending).insert(id, tx);
        let sent = write_frame(&mut *lock(&conn.stdin), &Frame::Req { id, call });
        let outcome = match sent {
            Err(_) => Err("extension process exited".to_string()),
            Ok(()) => rx.recv_timeout(self.cfg.request_timeout).map_err(|e| match e {
                std::sync::mpsc::RecvTimeoutError::Timeout => "request timed out".to_string(),
                std::sync::mpsc::RecvTimeoutError::Disconnected => "extension process exited".to_string(),
            }),
        };
        if outcome.is_err() {
            self.crash(inner);
        }
        outcome
    }
}

impl Drop for ExtensionProcess {
    fn drop(&mut self) {
        let mut inner = lock(&self.inner);
        if let Some(mut c) = inner.conn.take() {
            let _ = write_frame(&mut *lock(&c.stdin), &Frame::Req { id: 0, call: Call::Shutdown });
            let _ = c.child.kill();
            let _ = c.child.wait();
        }
    }
}
