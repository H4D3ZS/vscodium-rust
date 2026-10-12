use portable_pty::{native_pty_system, CommandBuilder, PtySize};
use vscode_rust_app::domain::terminal::vt::Color;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};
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
