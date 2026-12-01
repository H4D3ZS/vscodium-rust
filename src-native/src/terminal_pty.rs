use portable_pty::{native_pty_system, Child, ChildKiller, CommandBuilder, MasterPty, PtySize};
use ::engine::domain::terminal::vt::Color;
use crate::domain::capped::CappedLines;
use crate::domain::terminal::{
    WarpEvent, MAX_BLOCK_BYTES, MAX_BLOCK_LINES, MAX_BLOCK_LINE_BYTES, WARP_EVENT_QUEUE,
};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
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

/// A run of text sharing one style, as the renderer wants it.
#[derive(Clone, Debug, PartialEq)]
pub struct TextRun {
    pub text: String,
    pub fg: Color,
    /// Packed `vt::Attrs` bits.
    pub attrs: u8,
}

pub struct NativePtySession {
    pub id: String,
    pub title: String,
    pub writer: Arc<Mutex<Box<dyn Write + Send>>>,
    /// The bundled **session** — which owns the emulator.
    ///
    /// Was a bare `vt::Terminal`, which meant a full-screen program running on
    /// this PTY had a *second* emulator and a second scrollback, separate from
    /// the session's. One session, one screen.
    ///
    /// This replaced a hand-rolled line accumulator that locked a mutex and
    /// cloned a `String` for *every character* of output, dropped multi-byte
    /// characters split across reads, and could not interpret an escape
    /// sequence — so `cargo`'s progress bars and anything coloured arrived as
    /// visible `[2K[1G` garbage.
    pub session: Arc<Mutex<::engine::domain::terminal::session::Session>>,
    /// The line being typed, kept for the callers that read it directly.
    pub active_prompt: Arc<Mutex<String>>,
    /// Changes whenever the screen does, so the UI can skip copying it.
    revision: Arc<AtomicU64>,
    process: Option<PtyChild>,
}

impl Drop for NativePtySession {
    fn drop(&mut self) {
        if let Some(process) = self.process.take() {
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
    session: Arc<Mutex<::engine::domain::terminal::session::Session>>,
    active_prompt: Arc<Mutex<String>>,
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
                        if let Ok(mut t) = session.lock() {
                            t.feed(&buf[..n]);
                            let (row, _) = t.term.cursor();
                            let line = t.term.row_text(row);
                            if let Ok(mut p) = active_prompt.lock() {
                                *p = line;
                            }
                            revision.store(next_revision(), Ordering::Release);
                        }
                    }
                    _ => break,
                }
            }
        })
        .map(|_| ())
        .map_err(|e| format!("Failed to spawn reader thread: {e}"))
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
        let pty_system = native_pty_system();
        let pair = pty_system
            .openpty(PtySize {
                rows: 30,
                cols: 120,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| format!("Failed to open PTY: {e}"))?;

        let mut cmd = CommandBuilder::new(shell_cmd);
        cmd.cwd(cwd.as_os_str());

        let lower = shell_cmd.to_lowercase();
        let is_bash = lower.contains("bash") || lower.ends_with("sh.exe") || shell_cmd == "sh";
        if is_bash {
            cmd.args(["--login", "-i"]);
        } else if lower.contains("powershell") || lower.ends_with("pwsh.exe") {
            cmd.arg("-NoLogo");
        }

        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        cmd.env("LANG", "en_US.UTF-8");

        if let Some(path) = ::engine::domain::workspace::ide_shell::augmented_path_for_git_bash() {
            cmd.env("PATH", path);
        }

        let child = pair
            .slave
            .spawn_command(cmd)
            .map_err(|e| format!("Failed to spawn shell '{shell_cmd}': {e}"))?;

        let writer = pair
            .master
            .take_writer()
            .map_err(|e| format!("Failed to take writer: {e}"))?;
        let reader = pair
            .master
            .try_clone_reader()
            .map_err(|e| format!("Failed to clone reader: {e}"))?;

        // 24x80 until the panel reports its real size; `resize` follows.
        // The PTY child drives the screen, so the session starts in raw mode;
        // its own line editor would otherwise compete with the program for
        // keystrokes.
        let session = Arc::new(Mutex::new(
            ::engine::domain::terminal::session::Session::new(
                cwd.to_path_buf(),
                24,
                80,
            ),
        ));
        let active_prompt = Arc::new(Mutex::new(String::new()));
        let revision = Arc::new(AtomicU64::new(next_revision()));

        spawn_pty_reader(
            title,
            reader,
            session.clone(),
            active_prompt.clone(),
            revision.clone(),
        )?;

        Ok(Self {
            id: title.to_string(),
            title: title.to_string(),
            writer: Arc::new(Mutex::new(writer)),
            session,
            active_prompt,
            revision,
            process: Some(PtyChild {
                child,
                master: pair.master,
            }),
        })
    }

    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }

    fn touch(&self) {
        self.revision.store(next_revision(), Ordering::Release);
    }

    /// Write raw bytes directly to the PTY stream (for interactive keystrokes)
    pub fn write_raw(&self, data: &[u8]) -> Result<(), String> {
        let mut w = self
            .writer
            .lock()
            .map_err(|e| format!("Poisoned writer lock: {e}"))?;
        w.write_all(data)
            .map_err(|e| format!("Write failed: {e}"))?;
        w.flush().map_err(|e| format!("Flush failed: {e}"))?;
        Ok(())
    }

    /// Write a string slice directly to the PTY without adding newline
    pub fn write_input(&self, data: &str) -> Result<(), String> {
        self.write_raw(data.as_bytes())
    }

    /// Send a complete command line with CRLF to the PTY
    pub fn send_line(&self, line: &str) -> Result<(), String> {
        let mut payload = line.to_string();
        if !payload.ends_with('\n') {
            payload.push_str("\r\n");
        }
        self.write_raw(payload.as_bytes())
    }

    /// Send Ctrl+C interrupt (0x03) to cancel running command
    pub fn send_interrupt(&self) -> Result<(), String> {
        self.write_raw(&[0x03])
    }

    pub fn clear(&self) {
        if let Ok(mut t) = self.session.lock() {
            // The same sequences `clear` sends, so the emulator is the only
            // thing that knows how a screen is wiped.
            t.feed(b"\x1b[H\x1b[2J\x1b[3J");
        }
        if let Ok(mut ap) = self.active_prompt.lock() {
            ap.clear();
        }
        self.touch();
    }

    /// Everything the user can scroll through: history then the live screen.
    ///
    /// Blank trailing rows are dropped, or an 80x24 screen would always report
    /// 24 lines with the prompt buried in the middle.
    /// At most the last `max` of those lines are copied.
    pub fn poll_tail(&self, max: usize) -> Vec<String> {
        let Ok(t) = self.session.lock() else {
            return Vec::new();
        };
        let screen = t.term.screen_text();
        let last = screen
            .iter()
            .rposition(|l| !l.is_empty())
            .map(|i| i + 1)
            .unwrap_or(0);
        let mut out = t.term.scrollback_tail_text(max.saturating_sub(last));
        out.extend(screen.into_iter().take(last));
        out.drain(..out.len().saturating_sub(max));
        out
    }

    /// The visible grid with its colours, for the renderer.
    ///
    /// Returned as runs of identically-styled text rather than per cell: a
    /// 80x24 screen is 1,920 cells but only a handful of style changes, and one
    /// element per cell would be the slowest possible way to draw it.
    pub fn screen_spans(&self) -> Vec<Vec<TextRun>> {
        let Ok(t) = self.session.lock() else {
            return Vec::new();
        };
        let (rows, cols) = t.term.size();
        let mut out: Vec<Vec<TextRun>> = Vec::with_capacity(rows);
        for r in 0..rows {
            let mut runs: Vec<TextRun> = Vec::new();
            let mut current: Option<TextRun> = None;
            for c in 0..cols {
                let Some(cell) = t.term.cell(r, c) else { continue };
                match current.as_mut() {
                    Some(run) if run.fg == cell.fg && run.attrs == cell.attrs.bits() => {
                        run.text.push(cell.ch);
                    }
                    _ => {
                        if let Some(run) = current.take() {
                            runs.push(run);
                        }
                        current = Some(TextRun {
                            text: cell.ch.to_string(),
                            fg: cell.fg,
                            attrs: cell.attrs.bits(),
                        });
                    }
                }
            }
            if let Some(run) = current.take() {
                runs.push(run);
            }
            // Trim a trailing run of blanks so the row does not carry 80
            // spaces of padding into the layout.
            while runs
                .last()
                .is_some_and(|r| r.text.trim().is_empty() && r.fg == Color::Default)
            {
                runs.pop();
            }
            out.push(runs);
        }
        out
    }

    /// Tell the emulator the panel's size, so a program that asks gets the
    /// truth and wrapping matches what is drawn.
    pub fn resize(&self, rows: usize, cols: usize) {
        if let Ok(mut t) = self.session.lock() {
            t.resize(rows, cols);
        }
        self.touch();
    }

    pub fn cursor(&self) -> (usize, usize) {
        self.session
            .lock()
            .map(|t| t.term.cursor())
            .unwrap_or((0, 0))
    }

    pub fn get_active_prompt(&self) -> String {
        if let Ok(ap) = self.active_prompt.lock() {
            ap.clone()
        } else {
            String::new()
        }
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

/// Minimum spacing between live snapshots of one block.
const WARP_SNAPSHOT_INTERVAL: Duration = Duration::from_millis(33);

/// Turns a block's raw PTY bytes into capped logical lines.
///
/// A bare `\r` rewrites the current line as the bytes arrive: the content after
/// the last one wins. This turns a progress bar (`10%\r20%\r30%`) into its
/// final state and strips the `\r` of a CRLF, while leaving SGR colour escapes
/// untouched for `parse_ansi_line`.
#[doc(hidden)] // public only so the soak/perf tests can drive it headlessly
pub struct WarpOutput {
    /// An incomplete trailing UTF-8 sequence, at most three bytes between reads.
    tail: Vec<u8>,
    current: String,
    rewrite: bool,
    lines: CappedLines,
    dirty: bool,
    snapshot_at: Option<Instant>,
}

impl Default for WarpOutput {
    fn default() -> Self {
        Self {
            tail: Vec::new(),
            current: String::new(),
            rewrite: false,
            lines: CappedLines::new(MAX_BLOCK_LINES, MAX_BLOCK_BYTES, MAX_BLOCK_LINE_BYTES),
            dirty: false,
            snapshot_at: None,
        }
    }
}

impl WarpOutput {
    pub fn feed(&mut self, bytes: &[u8]) {
        let mut data = std::mem::take(&mut self.tail);
        data.extend_from_slice(bytes);
        let mut rest = data.as_slice();
        loop {
            let error = match std::str::from_utf8(rest) {
                Ok(text) => {
                    self.push_text(text);
                    break;
                }
                Err(error) => error,
            };
            let (valid, invalid) = rest.split_at(error.valid_up_to());
            self.push_text(&String::from_utf8_lossy(valid));
            let Some(bad) = error.error_len() else {
                // Incomplete: the rest of the sequence is in the next read.
                self.tail = invalid.to_vec();
                break;
            };
            self.push_text("\u{FFFD}");
            rest = &invalid[bad..];
        }
        self.dirty = true;
    }

    fn push_text(&mut self, text: &str) {
        for ch in text.chars() {
            match ch {
                '\n' => self.end_line(),
                '\r' => self.rewrite = true,
                _ => {
                    if std::mem::take(&mut self.rewrite) {
                        self.current.clear();
                    }
                    if self.current.len() + ch.len_utf8() > MAX_BLOCK_LINE_BYTES {
                        self.end_line();
                    }
                    self.current.push(ch);
                }
            }
        }
    }

    fn end_line(&mut self) {
        // Cloned, so each stored line is exactly sized and `current` keeps its
        // allocation.
        self.lines.push(self.current.clone());
        self.current.clear();
        self.rewrite = false;
    }

    /// The output so far, if it changed and the last snapshot is old enough.
    pub fn take_snapshot(&mut self, now: Instant) -> Option<Vec<String>> {
        let too_soon = self
            .snapshot_at
            .is_some_and(|at| now.duration_since(at) < WARP_SNAPSHOT_INTERVAL);
        if !self.dirty || too_soon {
            return None;
        }
        self.dirty = false;
        self.snapshot_at = Some(now);
        let mut snapshot: Vec<String> = self.lines.iter().cloned().collect();
        if !self.current.is_empty() {
            snapshot.push(self.current.clone());
        }
        Some(snapshot)
    }

    /// The complete output; leaves this empty and clean.
    pub fn finish(&mut self) -> Vec<String> {
        if !std::mem::take(&mut self.tail).is_empty() {
            self.push_text("\u{FFFD}");
        }
        if !self.current.is_empty() {
            self.end_line();
        }
        self.dirty = false;
        let empty = CappedLines::new(0, 0, 0);
        std::mem::replace(&mut self.lines, empty).into_vec()
    }
}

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
        .push(WarpEvent::Output { id: id.to_string(), lines });
}

fn push_finish(id: &str, duration_ms: u64, exit_code: i32) {
    WARP_EVENT_QUEUE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(WarpEvent::Finish { id: id.to_string(), duration_ms, exit_code });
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
            push_output(&block_id, vec![format!("\x1b[31mFailed to open PTY: {e}\x1b[0m")]);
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
    if let Some(path) = ::engine::domain::workspace::ide_shell::augmented_path_for_git_bash() {
        cmd.env("PATH", path);
    }

    let child = match pair.slave.spawn_command(cmd) {
        Ok(c) => c,
        Err(e) => {
            push_output(&block_id, vec![format!("\x1b[31mFailed to launch process: {e}\x1b[0m")]);
            push_finish(&block_id, t0.elapsed().as_millis() as u64, 1);
            return;
        }
    };
    let killer = child.clone_killer();

    let writer = match pair.master.take_writer() {
        Ok(w) => w,
        Err(e) => {
            push_output(&block_id, vec![format!("\x1b[31mFailed to take PTY writer: {e}\x1b[0m")]);
            push_finish(&block_id, t0.elapsed().as_millis() as u64, 1);
            return;
        }
    };
    let reader = match pair.master.try_clone_reader() {
        Ok(r) => r,
        Err(e) => {
            push_output(&block_id, vec![format!("\x1b[31mFailed to clone PTY reader: {e}\x1b[0m")]);
            push_finish(&block_id, t0.elapsed().as_millis() as u64, 1);
            return;
        }
    };
    // Drop the slave so the master reader sees EOF once the child exits; the
    // writer/reader handles keep the PTY alive after `pair` goes out of scope
    // (same pattern the classic session relies on).
    drop(pair.slave);

    let output = Arc::new(Mutex::new(WarpOutput::default()));
    WARP_PROCS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(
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

/// Whether a block's process is still registered as running.
#[allow(dead_code)]
pub fn warp_is_running(id: &str) -> bool {
    WARP_PROCS
        .lock()
        .map(|m| m.contains_key(id))
        .unwrap_or(false)
}

#[allow(dead_code)]
fn strip_ansi_codes(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_escape = false;

    for c in s.chars() {
        if c == '\x1b' {
            in_escape = true;
        } else if in_escape {
            if c.is_ascii_alphabetic() {
                in_escape = false;
            }
        } else {
            out.push(c);
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::{WarpOutput, MAX_BLOCK_BYTES, MAX_BLOCK_LINE_BYTES, WARP_SNAPSHOT_INTERVAL};
    use std::time::Instant;

    #[test]
    fn invalid_utf8_does_not_stall_output() {
        let mut out = WarpOutput::default();
        out.feed(&[b'a', 0xFF, b'\n', b'b', b'\n']);
        assert!(out.tail.is_empty());
        assert_eq!(out.finish(), vec!["a\u{FFFD}", "b"]);
    }

    #[test]
    fn utf8_split_across_reads_is_reassembled() {
        let mut out = WarpOutput::default();
        let bytes = "é€\n".as_bytes();
        for b in bytes {
            out.feed(std::slice::from_ref(b));
        }
        assert_eq!(out.finish(), vec!["é€"]);
    }

    #[test]
    fn carriage_return_rewrites_and_crlf_are_collapsed() {
        let mut out = WarpOutput::default();
        out.feed(b"10%\r20%\r30%\r\ndone\r\n");
        assert_eq!(out.finish(), vec!["30%", "done"]);
    }

    #[test]
    fn newline_free_output_stays_bounded() {
        let mut out = WarpOutput::default();
        let chunk = [0u8; 8192];
        for _ in 0..1024 {
            out.feed(&chunk);
        }
        assert!(out.current.len() <= MAX_BLOCK_LINE_BYTES);
        let kept: usize = out.finish().iter().map(String::len).sum();
        assert!(kept <= MAX_BLOCK_BYTES, "kept {kept}");
    }

    #[test]
    fn snapshots_are_coalesced_and_throttled() {
        let mut out = WarpOutput::default();
        let t0 = Instant::now();
        out.feed(b"one\n");
        out.feed(b"two\n");
        assert_eq!(out.take_snapshot(t0).unwrap(), vec!["one", "two"]);
        assert!(out.take_snapshot(t0 + WARP_SNAPSHOT_INTERVAL).is_none(), "unchanged");
        out.feed(b"three");
        assert!(out.take_snapshot(t0).is_none(), "too soon");
        let later = out.take_snapshot(t0 + WARP_SNAPSHOT_INTERVAL).unwrap();
        assert_eq!(later, vec!["one", "two", "three"]);
        assert_eq!(out.finish().len(), 3);
        assert!(out.take_snapshot(t0 + WARP_SNAPSHOT_INTERVAL * 3).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn dropping_a_session_kills_and_reaps_the_shell() {
        let session = super::NativePtySession::spawn_with_shell(
            &std::env::temp_dir(),
            "/bin/sh",
            "test",
        )
        .unwrap();
        let pid = session.process.as_ref().unwrap().child.process_id().unwrap() as i32;
        // A foreground job that ignores hangup, as a dev server might.
        session.send_line("trap '' HUP; sleep 60").unwrap();
        let pause = || std::thread::sleep(std::time::Duration::from_millis(50));
        let master = &session.process.as_ref().unwrap().master;
        let job = (0..100)
            .find_map(|_| {
                pause();
                master.process_group_leader().filter(|group| *group != pid)
            })
            .expect("the job never reached the foreground");
        drop(session);
        // An unreaped zombie would still accept signal 0.
        let gone = |target: i32| {
            (0..100).any(|_| {
                pause();
                unsafe { libc::kill(target, 0) != 0 }
            })
        };
        assert!(gone(pid), "shell {pid} survived");
        assert!(gone(-job), "foreground job group {job} survived");
    }
}
