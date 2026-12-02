use crate::domain::terminal::{WarpEvent, WARP_EVENT_QUEUE};
use ::engine::domain::terminal::vt::Terminal;
use portable_pty::{native_pty_system, Child, ChildKiller, CommandBuilder, MasterPty, PtySize};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// Source of screen revisions. Global, so a revision also identifies which
/// session it came from.
static NEXT_REVISION: AtomicU64 = AtomicU64::new(1);

fn next_revision() -> u64 {
    NEXT_REVISION.fetch_add(1, Ordering::Relaxed)
}

/// The shell process and PTY master, kept so closing a terminal can end them.
struct PtyChild {
    child: Box<dyn Child + Send + Sync>,
    master: Box<dyn MasterPty + Send>,
}

impl PtyChild {
    /// Hang up, then force-kill the shell and its foreground job, and reap the
    /// shell. Blocks briefly, so run it off the UI thread.
    fn shutdown(mut self) {
        #[cfg(unix)]
        let foreground = self.master.process_group_leader();
        #[cfg(unix)]
        signal_group(foreground, libc::SIGHUP);
        let _ = self.child.kill();
        #[cfg(unix)]
        signal_group(foreground, libc::SIGKILL);
        let _ = self.child.wait();
        drop(self.master);
    }
}

#[cfg(unix)]
fn signal_group(pgrp: Option<i32>, signal: i32) {
    // `killpg(0)` and `killpg(1)` would hit our own group or everything.
    if let Some(pgrp) = pgrp.filter(|p| *p > 1) {
        unsafe { libc::killpg(pgrp, signal) };
    }
}

mod input;
mod screen;

pub struct NativePtySession {
    pub id: String,
    pub title: String,
    input: input::PtyInput,
    /// The PTY child owns the prompt and line editing.
    pub(crate) grid: Arc<Mutex<Terminal>>,
    pub(crate) initial_directory: PathBuf,
    connected: Arc<AtomicBool>,
    /// Changes whenever the screen does, so the UI can skip copying it.
    revision: Arc<AtomicU64>,
    process: Option<Mutex<PtyChild>>,
}

impl Drop for NativePtySession {
    fn drop(&mut self) {
        self.connected.store(false, Ordering::Release);
        if let Some(process) = self.process.take() {
            let process = process
                .into_inner()
                .unwrap_or_else(|error| error.into_inner());
            let _ = thread::Builder::new()
                .name("pty-reaper".to_string())
                .spawn(move || process.shutdown());
        }
    }
}

/// Feed the classic session from its PTY until the shell goes away.
fn spawn_pty_reader(
    title: &str,
    mut reader: Box<dyn Read + Send>,
    grid: Arc<Mutex<Terminal>>,
    connected: Arc<AtomicBool>,
    revision: Arc<AtomicU64>,
) -> Result<(), String> {
    thread::Builder::new()
        .name(format!("pty-reader-{title}"))
        .spawn(move || {
            let mut buf = [0u8; 8192];
            loop {
                match reader.read(&mut buf) {
                    Ok(n) if n > 0 => {
                        // One lock and one parse per read, not per
                        // character. The emulator carries an incomplete
                        // UTF-8 sequence or a half-finished escape across
                        // chunk boundaries itself.
                        if let Ok(mut t) = grid.lock() {
                            t.feed(&buf[..n]);
                            revision.store(next_revision(), Ordering::Release);
                        }
                    }
                    _ => break,
                }
            }
            connected.store(false, Ordering::Release);
            revision.store(next_revision(), Ordering::Release);
        })
        .map(|_| ())
        .map_err(|e| format!("Failed to spawn reader thread: {e}"))
}

fn set_terminal_environment(cmd: &mut CommandBuilder) {
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");
    cmd.env("TERM_PROGRAM", "vscodium-rust");
    cmd.env_remove("TERM_PROGRAM_VERSION");
    cmd.env_remove("TERM_SESSION_ID");
}

impl NativePtySession {
    pub fn spawn(cwd: &Path) -> Result<Self, String> {
        let (shell, title) = if cfg!(windows) {
            if let Some(bash) = ::engine::domain::workspace::ide_shell::resolve_git_bash_exe() {
                (bash.to_string_lossy().to_string(), "1: bash".to_string())
            } else {
                ("powershell.exe".to_string(), "1: pwsh".to_string())
            }
        } else {
            let default_sh = std::env::var("SHELL").unwrap_or_else(|_| "bash".to_string());
            let title = if default_sh.contains("zsh") {
                "1: zsh".to_string()
            } else if default_sh.contains("fish") {
                "1: fish".to_string()
            } else {
                "1: bash".to_string()
            };
            (default_sh, title)
        };
        Self::spawn_with_shell(cwd, &shell, &title)
    }

    pub fn spawn_with_shell(cwd: &Path, shell_cmd: &str, title: &str) -> Result<Self, String> {
        let mut cmd = CommandBuilder::new(shell_cmd);
        cmd.cwd(cwd.as_os_str());

        let lower = shell_cmd.to_lowercase();
        let is_bash = lower.contains("bash") || lower.ends_with("sh.exe") || shell_cmd == "sh";
        if is_bash {
            cmd.args(["--login", "-i"]);
        } else if lower.contains("powershell") || lower.ends_with("pwsh.exe") {
            cmd.arg("-NoLogo");
        }

        set_terminal_environment(&mut cmd);
        cmd.env("LANG", "en_US.UTF-8");

        if let Some(path) = ::engine::domain::workspace::ide_shell::augmented_path_for_git_bash() {
            cmd.env("PATH", path);
        }

        Self::spawn_command(cwd, cmd, title)
    }

    pub(crate) fn spawn_harness(
        cwd: &Path,
        binary: &Path,
        args: &[&str],
        title: &str,
    ) -> Result<Self, String> {
        let mut cmd = CommandBuilder::new(binary.as_os_str());
        cmd.cwd(cwd);
        cmd.args(args);
        set_terminal_environment(&mut cmd);
        cmd.env("PATH", core_kit::runtime_env::augmented_path());
        Self::spawn_command(cwd, cmd, title)
    }

    fn spawn_command(cwd: &Path, cmd: CommandBuilder, title: &str) -> Result<Self, String> {
        let pty_system = native_pty_system();
        let pair = pty_system
            .openpty(PtySize {
                rows: 30,
                cols: 120,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| format!("Failed to open PTY: {e}"))?;

        let writer = pair
            .master
            .take_writer()
            .map_err(|e| format!("Failed to take writer: {e}"))?;
        let reader = pair
            .master
            .try_clone_reader()
            .map_err(|e| format!("Failed to clone reader: {e}"))?;

        let connected = Arc::new(AtomicBool::new(true));
        let input = input::PtyInput::spawn(writer, connected.clone())?;
        let child = pair
            .slave
            .spawn_command(cmd)
            .map_err(|e| format!("Failed to start {title}: {e}"))?;
        drop(pair.slave);
        let session = Self {
            id: title.to_string(),
            title: title.to_string(),
            input,
            grid: Arc::new(Mutex::new(Terminal::new(30, 120))),
            initial_directory: cwd.to_path_buf(),
            connected,
            revision: Arc::new(AtomicU64::new(next_revision())),
            process: Some(Mutex::new(PtyChild {
                child,
                master: pair.master,
            })),
        };
        spawn_pty_reader(
            title,
            reader,
            session.grid.clone(),
            session.connected.clone(),
            session.revision.clone(),
        )?;
        Ok(session)
    }

    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Acquire)
    }

    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }

    fn touch(&self) {
        self.revision.store(next_revision(), Ordering::Release);
    }

    /// Queue bytes in order without blocking the caller on the PTY.
    pub fn write_raw(&self, data: &[u8]) -> Result<(), String> {
        if !self.is_connected() {
            return Err("Terminal has closed".into());
        }
        self.input.send(data)
    }

    /// Queue text without adding a line ending.
    pub fn write_input(&self, data: &str) -> Result<(), String> {
        self.write_raw(data.as_bytes())
    }

    /// Submit a command with one Enter keystroke.
    pub fn send_line(&self, line: &str) -> Result<(), String> {
        let line = if line.ends_with("\r\n") {
            &line[..line.len() - 1]
        } else {
            line
        };
        if line.ends_with(['\r', '\n']) {
            return self.write_raw(line.as_bytes());
        }
        let mut payload = line.to_string();
        payload.push('\r');
        self.write_raw(payload.as_bytes())
    }

    /// Send Ctrl+C interrupt (0x03) to cancel running command
    pub fn send_interrupt(&self) -> Result<(), String> {
        self.write_raw(&[0x03])
    }

    pub fn clear(&self) {
        if let Ok(mut t) = self.grid.lock() {
            // The same sequences `clear` sends, so the emulator is the only
            // thing that knows how a screen is wiped.
            t.feed(b"\x1b[H\x1b[2J\x1b[3J");
            self.touch();
        }
    }

    /// Everything the user can scroll through: history then the live screen.
    ///
    /// Blank trailing rows are dropped, or an 80x24 screen would always report
    /// 24 lines with the prompt buried in the middle.
    /// At most the last `max` of those lines are copied.
    pub fn poll_tail(&self, max: usize) -> Vec<String> {
        let Ok(t) = self.grid.lock() else {
            return Vec::new();
        };
        let screen = t.screen_text();
        let last = screen
            .iter()
            .rposition(|l| !l.is_empty())
            .map(|i| i + 1)
            .unwrap_or(0);
        let mut out = t.scrollback_tail_text(max.saturating_sub(last));
        out.extend(screen.into_iter().take(last));
        out.drain(..out.len().saturating_sub(max));
        out
    }
}

// ───────────────────────── Warp command blocks ─────────────────────────────
//
// A Warp block runs ONE command. Unlike the classic session (a persistent shell
// PTY), each block spawns its own PTY around the command so it is:
//   * a real TTY — programs emit colour and progress, and detect interactivity;
//   * interactive — the user can type answers to a prompt into the block's stdin;
//   * streaming — output appears live, not only when the command exits;
//   * killable — Ctrl-C / Stop reach the running child.
//
// Output is kept as cooked logical lines (SGR escapes preserved inline for the
// renderer; carriage-return rewrites collapsed so progress bars and CRLF do not
// leave garbage) and streamed to the UI through `WARP_EVENT_QUEUE`.

mod warp_output;
pub use warp_output::WarpOutput;

/// Live handles for a running Warp block: its PTY stdin writer, a killer and
/// the output collected so far.
pub struct WarpProc {
    writer: Mutex<Box<dyn Write + Send>>,
    killer: Mutex<Box<dyn ChildKiller + Send + Sync>>,
    pid: Option<u32>,
    output: Arc<Mutex<WarpOutput>>,
}

/// Running Warp blocks, keyed by block id. Entries are inserted when a block
/// starts and removed when its reader thread observes the child exit (or on an
/// explicit kill).
pub static WARP_PROCS: LazyLock<Mutex<HashMap<String, Arc<WarpProc>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn push_output(id: &str, lines: Vec<String>) {
    WARP_EVENT_QUEUE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(WarpEvent::Output {
            id: id.to_string(),
            lines,
        });
}

fn push_finish(id: &str, duration_ms: u64, exit_code: i32) {
    WARP_EVENT_QUEUE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(WarpEvent::Finish {
            id: id.to_string(),
            duration_ms,
            exit_code,
        });
}

/// Everything the UI should apply now: at most one live snapshot per running
/// block, followed by the queued final output and finish notices.
pub fn drain_warp_events() -> Vec<WarpEvent> {
    let running: Vec<(String, Arc<WarpProc>)> = WARP_PROCS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .map(|(id, proc)| (id.clone(), proc.clone()))
        .collect();
    let now = Instant::now();
    // Live snapshots come first, so a final output queued meanwhile wins.
    let mut events: Vec<WarpEvent> = running
        .into_iter()
        .filter_map(|(id, proc)| {
            let lines = proc
                .output
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take_snapshot(now)?;
            Some(WarpEvent::Output { id, lines })
        })
        .collect();
    events.append(&mut WARP_EVENT_QUEUE.lock().unwrap_or_else(|e| e.into_inner()));
    events
}

/// Collect a block's output until the PTY closes, then reap the child.
fn read_warp_block(
    block_id: &str,
    mut reader: Box<dyn Read + Send>,
    mut child: Box<dyn Child + Send + Sync>,
    output: &Mutex<WarpOutput>,
    started: Instant,
) {
    let mut buf = [0u8; 8192];
    loop {
        match reader.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => output
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .feed(&buf[..n]),
        }
    }
    let exit_code = child.wait().map(|s| s.exit_code() as i32).unwrap_or(-1);
    let lines = output.lock().unwrap_or_else(|e| e.into_inner()).finish();
    push_output(block_id, lines);
    push_finish(block_id, started.elapsed().as_millis() as u64, exit_code);
    WARP_PROCS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(block_id);
}

/// Spawn `exec_path exec_args` in `cwd` under a dedicated PTY for the given
/// block id. Returns immediately; output streams via `WARP_EVENT_QUEUE` and the
/// process is registered in `WARP_PROCS` until it exits.
pub fn run_warp_block(block_id: String, exec_path: String, exec_args: Vec<String>, cwd: PathBuf) {
    let t0 = std::time::Instant::now();

    let pty_system = native_pty_system();
    let pair = match pty_system.openpty(PtySize {
        rows: 30,
        cols: 120,
        pixel_width: 0,
        pixel_height: 0,
    }) {
        Ok(p) => p,
        Err(e) => {
            push_output(
                &block_id,
                vec![format!("\x1b[31mFailed to open PTY: {e}\x1b[0m")],
            );
            push_finish(&block_id, t0.elapsed().as_millis() as u64, 1);
            return;
        }
    };

    let mut cmd = CommandBuilder::new(&exec_path);
    cmd.args(&exec_args);
    cmd.cwd(cwd.as_os_str());
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");
    cmd.env("LANG", "en_US.UTF-8");
    let path = ::engine::domain::workspace::ide_shell::augmented_path_for_git_bash()
        .unwrap_or_else(core_kit::runtime_env::augmented_path);
    cmd.env("PATH", path);

    let child = match pair.slave.spawn_command(cmd) {
        Ok(c) => c,
        Err(e) => {
            push_output(
                &block_id,
                vec![format!("\x1b[31mFailed to launch process: {e}\x1b[0m")],
            );
            push_finish(&block_id, t0.elapsed().as_millis() as u64, 1);
            return;
        }
    };
    let killer = child.clone_killer();

    let writer = match pair.master.take_writer() {
        Ok(w) => w,
        Err(e) => {
            push_output(
                &block_id,
                vec![format!("\x1b[31mFailed to take PTY writer: {e}\x1b[0m")],
            );
            push_finish(&block_id, t0.elapsed().as_millis() as u64, 1);
            return;
        }
    };
    let reader = match pair.master.try_clone_reader() {
        Ok(r) => r,
        Err(e) => {
            push_output(
                &block_id,
                vec![format!("\x1b[31mFailed to clone PTY reader: {e}\x1b[0m")],
            );
            push_finish(&block_id, t0.elapsed().as_millis() as u64, 1);
            return;
        }
    };
    // Drop the slave so the master reader sees EOF once the child exits; the
    // writer/reader handles keep the PTY alive after `pair` goes out of scope
    // (same pattern the classic session relies on).
    drop(pair.slave);

    let output = Arc::new(Mutex::new(WarpOutput::default()));
    WARP_PROCS.lock().unwrap_or_else(|e| e.into_inner()).insert(
        block_id.clone(),
        Arc::new(WarpProc {
            writer: Mutex::new(writer),
            killer: Mutex::new(killer),
            pid: child.process_id(),
            output: output.clone(),
        }),
    );

    let _ = thread::Builder::new()
        .name(format!("warp-block-{block_id}"))
        .spawn(move || read_warp_block(&block_id, reader, child, &output, t0));
}

/// Write bytes to a running block's stdin (e.g. an answer to a prompt).
pub fn warp_write_stdin(id: &str, data: &[u8]) {
    let proc = WARP_PROCS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(id)
        .cloned();
    if let Some(p) = proc {
        if let Ok(mut w) = p.writer.lock() {
            let _ = w.write_all(data);
            let _ = w.flush();
        }
    }
}

/// Send Ctrl-C (0x03) to a running block.
pub fn warp_interrupt(id: &str) {
    warp_write_stdin(id, &[0x03]);
}

/// Forcibly kill a running block's child process.
pub fn warp_kill(id: &str) {
    let proc = WARP_PROCS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(id)
        .cloned();
    if let Some(p) = proc {
        if let Ok(mut k) = p.killer.lock() {
            let _ = k.kill();
        }
        escalate_kill(id.to_string(), p);
    }
}

/// `ChildKiller` only hangs up on Unix; force-kill the block's process group if
/// it is still registered after a grace period.
fn escalate_kill(id: String, proc: Arc<WarpProc>) {
    #[cfg(unix)]
    let _ = thread::Builder::new()
        .name("warp-kill".to_string())
        .spawn(move || {
            thread::sleep(Duration::from_millis(500));
            let still_running = WARP_PROCS
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(&id)
                .is_some_and(|live| Arc::ptr_eq(live, &proc));
            if still_running {
                signal_group(proc.pid.map(|pid| pid as i32), libc::SIGKILL);
            }
        });
    #[cfg(not(unix))]
    let _ = (id, proc);
}

#[cfg(test)]
mod tests;
