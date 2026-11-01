use portable_pty::{native_pty_system, Child, ChildKiller, CommandBuilder, PtySize};
use vscode_rust_app::domain::terminal::vt::Color;
use vscode_rust_app::domain::terminal::{WarpEvent, WARP_EVENT_QUEUE};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::thread;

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
    pub session: Arc<Mutex<vscode_rust_app::domain::terminal::session::Session>>,
    /// The line being typed, kept for the callers that read it directly.
    pub active_prompt: Arc<Mutex<String>>,
}

impl NativePtySession {
    pub fn spawn(cwd: &Path) -> Result<Self, String> {
        let (shell, title) = if cfg!(windows) {
            if let Some(bash) = vscode_rust_app::domain::workspace::ide_shell::resolve_git_bash_exe() {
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

        if let Some(path) = vscode_rust_app::domain::workspace::ide_shell::augmented_path_for_git_bash() {
            cmd.env("PATH", path);
        }

        let _child = pair
            .slave
            .spawn_command(cmd)
            .map_err(|e| format!("Failed to spawn shell '{shell_cmd}': {e}"))?;

        let writer = pair
            .master
            .take_writer()
            .map_err(|e| format!("Failed to take writer: {e}"))?;
        let mut reader = pair
            .master
            .try_clone_reader()
            .map_err(|e| format!("Failed to clone reader: {e}"))?;

        // 24x80 until the panel reports its real size; `resize` follows.
        // The PTY child drives the screen, so the session starts in raw mode;
        // its own line editor would otherwise compete with the program for
        // keystrokes.
        let session = Arc::new(Mutex::new(
            vscode_rust_app::domain::terminal::session::Session::new(
                cwd.to_path_buf(),
                24,
                80,
            ),
        ));
        let active_prompt = Arc::new(Mutex::new(String::new()));

        let term_clone = session.clone();
        let prompt_clone = active_prompt.clone();

        // Dedicated PTY reader thread.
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
                            if let Ok(mut t) = term_clone.lock() {
                                t.feed(&buf[..n]);
                                let (row, _) = t.term.cursor();
                                let line = t.term.row_text(row);
                                if let Ok(mut p) = prompt_clone.lock() {
                                    *p = line;
                                }
                            }
                        }
                        _ => break,
                    }
                }
            })
            .map_err(|e| format!("Failed to spawn reader thread: {e}"))?;

        Ok(Self {
            id: title.to_string(),
            title: title.to_string(),
            writer: Arc::new(Mutex::new(writer)),
            session,
            active_prompt,
        })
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
    }

    /// Everything the user can scroll through: history then the live screen.
    ///
    /// Blank trailing rows are dropped, or an 80x24 screen would always report
    /// 24 lines with the prompt buried in the middle.
    pub fn poll_lines(&self) -> Vec<String> {
        let Ok(t) = self.session.lock() else {
            return Vec::new();
        };
        let mut out = t.term.scrollback_text();
        let screen = t.term.screen_text();
        let last = screen
            .iter()
            .rposition(|l| !l.is_empty())
            .map(|i| i + 1)
            .unwrap_or(0);
        out.extend(screen.into_iter().take(last));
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

/// Cap on a single block's retained output lines, so a runaway `yes` does not
/// grow the block without bound.
const WARP_MAX_LINES: usize = 5000;

/// Live handles for a running Warp block: its PTY stdin writer and a killer.
pub struct WarpProc {
    writer: Mutex<Box<dyn Write + Send>>,
    killer: Mutex<Box<dyn ChildKiller + Send + Sync>>,
}

/// Running Warp blocks, keyed by block id. Entries are inserted when a block
/// starts and removed when its reader thread observes the child exit (or on an
/// explicit kill).
pub static WARP_PROCS: LazyLock<Mutex<HashMap<String, Arc<WarpProc>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Collapse carriage-return rewrites within one logical line: the content after
/// the last bare `\r` wins. This turns a progress bar (`10%\r20%\r30%`) into its
/// final state and strips the trailing `\r` of a CRLF, while leaving SGR colour
/// escapes untouched for `parse_ansi_line`.
fn cook_line(line: &str) -> String {
    if !line.contains('\r') {
        return line.to_string();
    }
    line.split('\r')
        .filter(|s| !s.is_empty())
        .next_back()
        .unwrap_or("")
        .to_string()
}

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
    if let Some(path) = vscode_rust_app::domain::workspace::ide_shell::augmented_path_for_git_bash() {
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
    let mut reader = match pair.master.try_clone_reader() {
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

    WARP_PROCS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(
            block_id.clone(),
            Arc::new(WarpProc {
                writer: Mutex::new(writer),
                killer: Mutex::new(killer),
            }),
        );

    let _ = thread::Builder::new()
        .name(format!("warp-block-{block_id}"))
        .spawn(move || {
            let mut child = child;
            let mut tail: Vec<u8> = Vec::new();
            let mut lines: Vec<String> = Vec::new();
            let mut cur = String::new();
            let mut buf = [0u8; 8192];

            loop {
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        tail.extend_from_slice(&buf[..n]);
                        // Decode the valid UTF-8 prefix; keep any partial
                        // trailing sequence for the next read.
                        let decoded = match std::str::from_utf8(&tail) {
                            Ok(s) => {
                                let s = s.to_string();
                                tail.clear();
                                s
                            }
                            Err(e) => {
                                let up = e.valid_up_to();
                                let s = String::from_utf8_lossy(&tail[..up]).into_owned();
                                tail.drain(0..up);
                                s
                            }
                        };
                        for ch in decoded.chars() {
                            if ch == '\n' {
                                lines.push(cook_line(&cur));
                                cur.clear();
                            } else {
                                cur.push(ch);
                            }
                        }
                        if lines.len() > WARP_MAX_LINES {
                            let excess = lines.len() - WARP_MAX_LINES;
                            lines.drain(0..excess);
                        }
                        let mut snap = lines.clone();
                        if !cur.is_empty() {
                            snap.push(cook_line(&cur));
                        }
                        push_output(&block_id, snap);
                    }
                    Err(_) => break,
                }
            }

            if !cur.is_empty() {
                lines.push(cook_line(&cur));
            }
            let exit_code = child.wait().map(|s| s.exit_code() as i32).unwrap_or(-1);
            push_output(&block_id, lines);
            push_finish(&block_id, t0.elapsed().as_millis() as u64, exit_code);
            WARP_PROCS
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&block_id);
        });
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
    }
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
