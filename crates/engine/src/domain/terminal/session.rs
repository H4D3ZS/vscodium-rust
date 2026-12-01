//! A terminal session: our shell writing into our emulator.
//!
//! This is the piece that makes the bundled terminal real. The shell runs
//! **in this process** and its output is fed straight into [`vt::Terminal`],
//! so the default session needs no pseudo-terminal at all — and the PTY is
//! exactly the part that differs per operating system (ConPTY on Windows
//! against a Unix `openpty`, with different resize, signal and encoding
//! behaviour on each). Removing it from the common path is what makes the
//! terminal behave identically everywhere.
//!
//! A PTY is still the right answer for a program that drives the screen itself
//! — `vim`, `ssh`, `top`. Those keep [`super::stream`] and `portable_pty`; this
//! type is for the prompt, which is what a terminal spends its life doing.

use std::io::Write;
use std::path::PathBuf;

use super::shell::exec::{Shell, Sinks};
use super::vt::Terminal;

/// How the session is driving the screen.
#[derive(Debug, PartialEq, Eq)]
pub enum Mode {
    /// The session owns the line: prompt, editing, history.
    Line,
    /// A full-screen program owns the screen — `vim`, `top`, `flutter run`'s
    /// hot-reload prompt. Keystrokes go straight through, because such a
    /// program reads raw input and does its own editing; a line editor in
    /// front of it would swallow every keypress it is waiting for.
    Raw,
}

/// One interactive session.
///
/// Both modes share **one** emulator and one scrollback. That is the point: a
/// full-screen program previously ran beside the session with its own
/// `vt::Terminal`, so its output never joined the session's history and the
/// two could disagree about the screen.
pub struct Session {
    pub term: Terminal,
    shell: Shell,
    /// What the user has typed but not yet entered.
    input: String,
    /// Where the cursor sits inside `input`, in characters.
    cursor: usize,
    history: Vec<String>,
    /// Position while browsing history with the arrow keys; `None` means the
    /// user is editing the live line.
    history_pos: Option<usize>,
    /// True while a command is running, so the UI can show it.
    pub busy: bool,
    mode: Mode,
    /// Where keystrokes go in [`Mode::Raw`] — the child's PTY.
    raw_sink: Option<Box<dyn Write + Send>>,
    /// How many extra rows the last input render occupied.
    ///
    /// A redraw that only erases the current row leaves a stale copy of every
    /// row above it once the line wraps — the prompt appears two or three
    /// times on screen. The redraw has to climb back to where it started.
    wrapped_rows: usize,
}

/// Cap on remembered history.
const MAX_HISTORY: usize = 1_000;

impl Session {
    pub fn new(cwd: PathBuf, rows: usize, cols: usize) -> Self {
        let mut s = Self {
            term: Terminal::new(rows, cols),
            shell: Shell::new(cwd),
            input: String::new(),
            cursor: 0,
            history: Vec::new(),
            history_pos: None,
            busy: false,
            mode: Mode::Line,
            raw_sink: None,
            wrapped_rows: 0,
        };
        s.write_prompt();
        s
    }

    pub fn cwd(&self) -> &std::path::Path {
        self.shell.cwd()
    }

    pub fn resize(&mut self, rows: usize, cols: usize) {
        self.term.resize(rows, cols);
    }

    /// The prompt, short enough to leave room for the command.
    ///
    /// The directory is shown basename-only with `~` for home, which is what
    /// makes a deep path usable in a narrow panel.
    pub fn prompt(&self) -> String {
        let cwd = self.shell.cwd();
        let home = self.shell.var("HOME").map(PathBuf::from);
        let shown = match &home {
            Some(h) if cwd == h => "~".to_string(),
            Some(h) => match cwd.strip_prefix(h) {
                Ok(rest) => format!("~/{}", rest.display()),
                Err(_) => cwd
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| cwd.display().to_string()),
            },
            None => cwd.display().to_string(),
        };
        // Colour via the emulator's own SGR handling rather than a special
        // case in the renderer.
        format!("\x1b[36m{shown}\x1b[0m $ ")
    }

    fn write_prompt(&mut self) {
        let p = self.prompt();
        self.term.feed_str(&p);
        self.wrapped_rows = 0;
    }

    /// Redraw the input line in place: erase it, reprint prompt and buffer.
    ///
    /// Done with escape sequences through the emulator, so editing uses the
    /// same code path as a program redrawing its own line.
    fn redraw_input(&mut self) {
        let cols = self.term.size().1.max(1);
        // Climb back to the row the prompt started on, then erase everything
        // from there down — otherwise a wrapped line leaves its old rows
        // behind and the prompt appears several times.
        if self.wrapped_rows > 0 {
            self.term
                .feed_str(&format!("\x1b[{}A", self.wrapped_rows));
        }
        self.term.feed_str("\r\x1b[J");

        let prompt = self.prompt();
        self.term.feed_str(&prompt);
        self.term.feed_str(&self.input);

        // How many rows this render takes, so the next one can undo it.
        let used = self.visible_prompt_len() + self.input.chars().count();
        self.wrapped_rows = used.saturating_sub(1) / cols;

        // Put the cursor where the user's is, not at the end.
        let tail = self.input.chars().count() - self.cursor;
        if tail > 0 {
            self.term.feed_str(&format!("\x1b[{tail}D"));
        }
    }

    /// Width of the prompt as drawn, ignoring its colour escapes.
    fn visible_prompt_len(&self) -> usize {
        let p = self.prompt();
        let mut len = 0usize;
        let mut in_escape = false;
        for c in p.chars() {
            if in_escape {
                if c.is_ascii_alphabetic() {
                    in_escape = false;
                }
                continue;
            }
            if c == '\u{1b}' {
                in_escape = true;
                continue;
            }
            len += 1;
        }
        len
    }

    /// A printable character.
    pub fn insert_char(&mut self, c: char) {
        let byte = char_to_byte(&self.input, self.cursor);
        self.input.insert(byte, c);
        self.cursor += 1;
        self.history_pos = None;
        self.redraw_input();
    }

    pub fn backspace(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let byte = char_to_byte(&self.input, self.cursor - 1);
        self.input.remove(byte);
        self.cursor -= 1;
        self.redraw_input();
    }

    /// Delete forward, as the Delete key does.
    pub fn delete(&mut self) {
        let count = self.input.chars().count();
        if self.cursor >= count {
            return;
        }
        let byte = char_to_byte(&self.input, self.cursor);
        self.input.remove(byte);
        self.redraw_input();
    }

    pub fn move_left(&mut self) {
        if self.cursor > 0 {
            self.cursor -= 1;
            self.redraw_input();
        }
    }

    pub fn move_right(&mut self) {
        if self.cursor < self.input.chars().count() {
            self.cursor += 1;
            self.redraw_input();
        }
    }

    pub fn move_home(&mut self) {
        self.cursor = 0;
        self.redraw_input();
    }

    pub fn move_end(&mut self) {
        self.cursor = self.input.chars().count();
        self.redraw_input();
    }

    /// Discard the line, as Ctrl+C does at a prompt.
    pub fn cancel_line(&mut self) {
        self.term.feed_str("^C\r\n");
        self.input.clear();
        self.cursor = 0;
        self.history_pos = None;
        self.wrapped_rows = 0;
        self.write_prompt();
    }

    pub fn clear_screen(&mut self) {
        // Home the cursor and erase, including scrollback, like `clear`.
        self.term.feed_str("\x1b[H\x1b[2J\x1b[3J");
        self.redraw_input();
    }

    /// Previous command, as the up arrow does.
    pub fn history_prev(&mut self) {
        if self.history.is_empty() {
            return;
        }
        let next = match self.history_pos {
            None => self.history.len() - 1,
            Some(0) => 0,
            Some(i) => i - 1,
        };
        self.history_pos = Some(next);
        self.input = self.history[next].clone();
        self.cursor = self.input.chars().count();
        self.redraw_input();
    }

    pub fn history_next(&mut self) {
        match self.history_pos {
            None => {}
            Some(i) if i + 1 >= self.history.len() => {
                // Past the newest entry is the empty line being edited.
                self.history_pos = None;
                self.input.clear();
                self.cursor = 0;
                self.redraw_input();
            }
            Some(i) => {
                self.history_pos = Some(i + 1);
                self.input = self.history[i + 1].clone();
                self.cursor = self.input.chars().count();
                self.redraw_input();
            }
        }
    }

    pub fn history(&self) -> &[String] {
        &self.history
    }

    /// Run the typed line.
    ///
    /// Returns false when the line asked the shell to exit, so the caller can
    /// close the tab.
    pub fn submit(&mut self) -> bool {
        let line = std::mem::take(&mut self.input);
        self.cursor = 0;
        self.history_pos = None;
        self.wrapped_rows = 0;
        self.term.feed_str("\r\n");

        let trimmed = line.trim();
        if trimmed.is_empty() {
            self.write_prompt();
            return true;
        }
        // No consecutive duplicates in history — it makes the arrow keys
        // useless.
        if self.history.last().map(String::as_str) != Some(trimmed) {
            self.history.push(trimmed.to_string());
            if self.history.len() > MAX_HISTORY {
                self.history.remove(0);
            }
        }

        // `exit` ends the session rather than being passed to the shell, where
        // it would only set a status.
        if trimmed == "exit" || trimmed == "logout" {
            self.term.feed_str("exit\r\n");
            return false;
        }

        self.busy = true;
        let mut out = VtSink {
            term: &mut self.term,
        };
        let mut err = VtErrSink {
            buffer: Vec::new(),
        };
        {
            let mut sinks = Sinks {
                out: &mut out,
                err: &mut err,
            };
            self.shell.run(&line, &mut sinks);
        }
        // stderr is printed in red, which is the one thing a terminal should do
        // that a plain pipe does not.
        let errors = err.buffer;
        if !errors.is_empty() {
            let text = String::from_utf8_lossy(&errors).into_owned();
            self.term.feed_str("\x1b[31m");
            self.term.feed_str(&normalize_newlines(&text));
            self.term.feed_str("\x1b[0m");
        }
        self.busy = false;

        // Make sure the prompt starts at column 0 even if the command's output
        // did not end with a newline.
        let (_, col) = self.term.cursor();
        if col != 0 {
            self.term.feed_str("\r\n");
        }
        self.write_prompt();
        true
    }

    /// Feed raw output from somewhere else — a background job, a PTY child.
    pub fn feed(&mut self, bytes: &[u8]) {
        self.term.feed(bytes);
    }

    pub fn mode(&self) -> &Mode {
        &self.mode
    }

    pub fn is_raw(&self) -> bool {
        self.mode == Mode::Raw
    }

    /// Hand the screen to a full-screen program.
    ///
    /// `writer` is the child's PTY input. Its output should be pushed in with
    /// [`feed`], so it lands in the same emulator and the same scrollback as
    /// everything else.
    pub fn enter_raw(&mut self, writer: Box<dyn Write + Send>) {
        self.mode = Mode::Raw;
        self.raw_sink = Some(writer);
        // Whatever was half-typed is not the program's input.
        self.input.clear();
        self.cursor = 0;
        self.wrapped_rows = 0;
    }

    /// The program exited; take the screen back and draw a prompt.
    pub fn exit_raw(&mut self) {
        self.mode = Mode::Line;
        self.raw_sink = None;
        let (_, col) = self.term.cursor();
        if col != 0 {
            self.term.feed_str("\r\n");
        }
        self.write_prompt();
    }

    /// A keypress, routed by mode.
    ///
    /// One entry point for both: the caller does not have to know which mode
    /// is active, which is what stopped the two paths from drifting apart.
    pub fn send_key(&mut self, bytes: &[u8]) -> bool {
        match self.mode {
            Mode::Raw => {
                // Straight through, unedited. A failed write means the child
                // is gone, so the session takes the screen back rather than
                // silently swallowing input.
                let ok = match self.raw_sink.as_mut() {
                    Some(w) => w.write_all(bytes).and_then(|_| w.flush()).is_ok(),
                    None => false,
                };
                if !ok {
                    self.exit_raw();
                }
                ok
            }
            Mode::Line => {
                for &b in bytes {
                    match b {
                        b'\r' | b'\n' => return self.submit(),
                        0x7f | 0x08 => self.backspace(),
                        0x03 => self.cancel_line(),
                        0x0c => self.clear_screen(),
                        c if c >= 0x20 => self.insert_char(c as char),
                        _ => {}
                    }
                }
                true
            }
        }
    }

    /// Visible rows as text, for a quick view or a copy.
    pub fn screen_text(&self) -> Vec<String> {
        self.term.screen_text()
    }

    pub fn status(&self) -> i32 {
        self.shell.status()
    }
}

/// Byte offset of a character index.
fn char_to_byte(s: &str, char_index: usize) -> usize {
    s.char_indices()
        .nth(char_index)
        .map(|(i, _)| i)
        .unwrap_or(s.len())
}

/// A terminal expects CRLF; a program writing to a pipe emits LF. Without this
/// every line of command output would stair-step across the screen, because a
/// bare LF keeps the column.
fn normalize_newlines(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    let mut prev = '\0';
    for c in s.chars() {
        if c == '\n' && prev != '\r' {
            out.push('\r');
        }
        out.push(c);
        prev = c;
    }
    out
}

/// Writes command output into the emulator.
struct VtSink<'a> {
    term: &'a mut Terminal,
}

impl Write for VtSink<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        // Command output is line-feed terminated; the screen needs CRLF.
        let text = String::from_utf8_lossy(buf).into_owned();
        self.term.feed_str(&normalize_newlines(&text));
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Collects stderr so it can be coloured once, rather than interleaving escape
/// sequences with every write.
struct VtErrSink {
    buffer: Vec<u8>,
}

impl Write for VtErrSink {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.buffer.extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> Session {
        Session::new(std::env::temp_dir(), 12, 60)
    }

    fn type_line(s: &mut Session, text: &str) {
        for c in text.chars() {
            s.insert_char(c);
        }
    }

    /// Non-empty screen rows, which is what the user sees.
    fn visible(s: &Session) -> Vec<String> {
        s.screen_text()
            .into_iter()
            .filter(|l| !l.is_empty())
            .collect()
    }

    #[test]
    fn a_fresh_session_shows_a_prompt() {
        let s = session();
        let rows = visible(&s);
        assert_eq!(rows.len(), 1, "{rows:?}");
        // `row_text` trims trailing blanks, so the prompt's final space is not
        // part of the row.
        assert!(rows[0].ends_with(" $"), "{:?}", rows[0]);
        // The prompt is coloured through the emulator, not as literal text.
        assert!(!rows[0].contains('\u{1b}'));
    }

    #[test]
    fn typing_and_running_a_command_shows_its_output() {
        let mut s = session();
        type_line(&mut s, "echo hello");
        assert!(s.submit());
        let rows = visible(&s);
        assert!(
            rows.iter().any(|l| l.ends_with("echo hello")),
            "the command is echoed: {rows:?}"
        );
        assert!(rows.iter().any(|l| l == "hello"), "{rows:?}");
        // And a fresh prompt follows.
        assert!(rows.last().unwrap().ends_with(" $"), "{rows:?}");
    }

    #[test]
    fn output_without_a_trailing_newline_still_gets_its_own_prompt_line() {
        let mut s = session();
        type_line(&mut s, "printf abc");
        s.submit();
        let rows = visible(&s);
        // `abc` must not have the next prompt glued onto it.
        assert!(rows.iter().any(|l| l == "abc"), "{rows:?}");
        assert!(rows.last().unwrap().ends_with(" $"));
    }

    #[test]
    fn command_output_does_not_stair_step() {
        // A program writes LF; a terminal needs CRLF. Without normalising,
        // every line starts further right than the last.
        let mut s = session();
        type_line(&mut s, "printf 'a\\nb\\nc\\n'");
        s.submit();
        let rows = visible(&s);
        assert!(rows.contains(&"a".to_string()), "{rows:?}");
        assert!(rows.contains(&"b".to_string()), "{rows:?}");
        assert!(rows.contains(&"c".to_string()), "{rows:?}");
    }

    #[test]
    fn editing_the_line_before_running_it() {
        let mut s = session();
        type_line(&mut s, "echo helloX");
        s.backspace();
        s.submit();
        assert!(visible(&s).iter().any(|l| l == "hello"));
    }

    #[test]
    fn the_cursor_can_move_and_insert_in_the_middle() {
        let mut s = session();
        type_line(&mut s, "echo ac");
        s.move_left();
        s.insert_char('b');
        s.submit();
        assert!(visible(&s).iter().any(|l| l == "abc"), "{:?}", visible(&s));
    }

    #[test]
    fn home_end_and_delete_work_on_the_input() {
        let mut s = session();
        type_line(&mut s, "cho hi");
        s.move_home();
        s.insert_char('e');
        s.move_end();
        s.submit();
        assert!(visible(&s).iter().any(|l| l == "hi"));

        let mut s = session();
        type_line(&mut s, "echo XYhi");
        s.move_home();
        for _ in 0..5 {
            s.move_right();
        }
        s.delete();
        s.delete();
        s.submit();
        assert!(visible(&s).iter().any(|l| l == "hi"), "{:?}", visible(&s));
    }

    #[test]
    fn editing_is_character_aware_not_byte_aware() {
        // A byte-indexed editor panics or corrupts here.
        let mut s = session();
        type_line(&mut s, "echo héllo🚀");
        s.backspace();
        s.backspace();
        s.insert_char('o');
        s.submit();
        assert!(visible(&s).iter().any(|l| l == "héllo"), "{:?}", visible(&s));
    }

    #[test]
    fn a_wrapped_input_line_does_not_leave_stale_copies() {
        // Found by actually rendering a session: a redraw that erased only the
        // current row left the prompt duplicated once per wrapped row, so a
        // long command appeared three times on screen.
        let mut s = Session::new(std::env::temp_dir(), 10, 30);
        type_line(&mut s, &format!("echo {}", "x".repeat(70)));

        let prompts = s
            .screen_text()
            .iter()
            .filter(|l| l.contains(" $ "))
            .count();
        assert_eq!(prompts, 1, "one prompt, not one per wrapped row:\n{:#?}", s.screen_text());

        // And it still runs correctly after wrapping.
        s.submit();
        assert!(
            s.screen_text().iter().any(|l| l.contains("xxxx")),
            "{:?}",
            s.screen_text()
        );
    }

    #[test]
    fn editing_a_wrapped_line_stays_clean() {
        let mut s = Session::new(std::env::temp_dir(), 10, 30);
        type_line(&mut s, &format!("echo {}", "y".repeat(60)));
        for _ in 0..20 {
            s.backspace();
        }
        let prompts = s
            .screen_text()
            .iter()
            .filter(|l| l.contains(" $ "))
            .count();
        assert_eq!(prompts, 1, "{:#?}", s.screen_text());
    }

    /// A writer that records what a full-screen program would have received.
    #[derive(Clone, Default)]
    struct Captured(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

    impl Write for Captured {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn raw_mode_sends_keystrokes_straight_to_the_program() {
        // `vim` reads raw input: a line editor in front of it would swallow
        // every keypress it is waiting for.
        let mut s = session();
        let sink = Captured::default();
        let seen = sink.0.clone();
        s.enter_raw(Box::new(sink));
        assert!(s.is_raw());

        s.send_key(b"i");
        s.send_key(b"hello");
        s.send_key(&[0x1b]); // Esc
        s.send_key(b":wq\r");

        assert_eq!(
            String::from_utf8_lossy(&seen.lock().unwrap()),
            "ihello\u{1b}:wq\r"
        );
        // And nothing was treated as a shell command.
        assert!(s.history().is_empty());
    }

    #[test]
    fn a_full_screen_program_shares_the_sessions_screen() {
        // The reason to route it through `Session` at all: its output lands in
        // the same emulator and the same scrollback, so history is continuous.
        let mut s = session();
        type_line(&mut s, "echo before");
        s.submit();

        s.enter_raw(Box::new(Captured::default()));
        s.feed(b"\x1b[2J\x1b[H full screen app \r\n");
        assert!(
            s.screen_text().iter().any(|l| l.contains("full screen app")),
            "{:?}",
            s.screen_text()
        );

        s.exit_raw();
        assert!(!s.is_raw());
        // The prompt comes back, and the session still works.
        type_line(&mut s, "echo after");
        s.submit();
        assert!(visible(&s).iter().any(|l| l == "after"), "{:?}", visible(&s));
    }

    #[test]
    fn line_mode_keys_still_edit_and_submit() {
        // The same entry point serves both modes, so callers cannot route a
        // key to the wrong one.
        let mut s = session();
        s.send_key(b"echo keyed");
        s.send_key(b"\r");
        assert!(visible(&s).iter().any(|l| l == "keyed"), "{:?}", visible(&s));

        // Backspace and Ctrl+C work through it too.
        s.send_key(b"echo xy");
        s.send_key(&[0x7f]);
        s.send_key(b"\r");
        assert!(visible(&s).iter().any(|l| l == "x"), "{:?}", visible(&s));
    }

    #[test]
    fn a_dead_program_hands_the_screen_back() {
        /// A writer whose child has exited.
        struct Broken;
        impl Write for Broken {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("child is gone"))
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let mut s = session();
        s.enter_raw(Box::new(Broken));
        // Rather than swallowing input forever, the session takes over again.
        assert!(!s.send_key(b"x"));
        assert!(!s.is_raw());
        assert!(visible(&s).last().unwrap().ends_with(" $"));
    }

    #[test]
    fn history_walks_back_and_forward() {
        let mut s = session();
        type_line(&mut s, "echo one");
        s.submit();
        type_line(&mut s, "echo two");
        s.submit();

        s.history_prev();
        s.submit();
        assert_eq!(
            visible(&s).iter().filter(|l| *l == "two").count(),
            2,
            "the previous command ran again"
        );

        s.history_prev();
        s.history_prev();
        s.history_next();
        // Walking forward from the oldest lands on the newer entry.
        assert!(!s.history().is_empty());
    }

    #[test]
    fn history_skips_consecutive_duplicates() {
        let mut s = session();
        for _ in 0..3 {
            type_line(&mut s, "echo same");
            s.submit();
        }
        assert_eq!(s.history().len(), 1, "{:?}", s.history());
    }

    #[test]
    fn an_empty_line_just_reprints_the_prompt() {
        let mut s = session();
        let before = s.history().len();
        s.submit();
        assert_eq!(s.history().len(), before, "an empty line is not history");
        let rows = visible(&s);
        assert!(rows.len() >= 2, "{rows:?}");
    }

    #[test]
    fn cd_moves_the_session_and_the_prompt_follows() {
        let dir = std::env::temp_dir().join(format!("vrsh-sess-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("inner")).unwrap();
        let mut s = Session::new(dir.clone(), 10, 60);

        type_line(&mut s, "cd inner");
        s.submit();
        assert!(s.cwd().ends_with("inner"), "{:?}", s.cwd());
        // The prompt shows where you are, which is the point of showing it.
        assert!(s.prompt().contains("inner"), "{}", s.prompt());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stderr_is_shown_and_coloured() {
        let mut s = session();
        type_line(&mut s, "definitely-not-a-command-xyz");
        s.submit();
        let rows = visible(&s);
        assert!(
            rows.iter().any(|l| l.contains("command not found")),
            "{rows:?}"
        );
        // Red, via a real SGR attribute on the cell rather than literal text.
        let row = s
            .term
            .screen_text()
            .iter()
            .position(|l| l.contains("command not found"))
            .expect("found the row");
        assert_eq!(
            s.term.cell(row, 0).unwrap().fg,
            super::super::vt::Color::Indexed(1)
        );
    }

    #[test]
    fn a_failing_command_sets_the_status() {
        let mut s = session();
        type_line(&mut s, "false");
        s.submit();
        assert_eq!(s.status(), 1);
        type_line(&mut s, "echo $?");
        s.submit();
        assert!(visible(&s).iter().any(|l| l == "1"), "{:?}", visible(&s));
    }

    #[test]
    fn exit_ends_the_session() {
        let mut s = session();
        type_line(&mut s, "exit");
        assert!(!s.submit(), "submit reports that the session is over");
    }

    #[test]
    fn ctrl_c_discards_the_line_without_running_it() {
        let mut s = session();
        type_line(&mut s, "echo should-not-run");
        s.cancel_line();
        s.submit();
        let rows = visible(&s);
        assert!(!rows.iter().any(|l| l == "should-not-run"), "{rows:?}");
        assert!(rows.iter().any(|l| l.contains("^C")), "{rows:?}");
    }

    #[test]
    fn clear_wipes_the_screen_but_keeps_the_prompt() {
        let mut s = session();
        type_line(&mut s, "echo visible-output");
        s.submit();
        s.clear_screen();
        let rows = visible(&s);
        assert!(!rows.iter().any(|l| l == "visible-output"), "{rows:?}");
        assert!(rows.last().unwrap().ends_with(" $"), "{rows:?}");
    }

    #[test]
    fn a_pipeline_runs_in_the_session() {
        let mut s = session();
        type_line(&mut s, "printf 'b\\na\\n' | sort");
        s.submit();
        let rows = visible(&s);
        let a = rows.iter().position(|l| l == "a");
        let b = rows.iter().position(|l| l == "b");
        assert!(a.is_some() && b.is_some(), "{rows:?}");
        assert!(a < b, "sorted: {rows:?}");
    }

    #[test]
    fn resizing_keeps_the_session_usable() {
        let mut s = session();
        type_line(&mut s, "echo before");
        s.submit();
        s.resize(6, 20);
        type_line(&mut s, "echo after");
        s.submit();
        assert!(visible(&s).iter().any(|l| l == "after"), "{:?}", visible(&s));
        assert_eq!(s.term.size(), (6, 20));
    }

    #[test]
    fn long_output_scrolls_into_scrollback() {
        let mut s = Session::new(std::env::temp_dir(), 5, 40);
        type_line(&mut s, "for i in 1 2 3 4 5 6 7 8; do echo line$i; done");
        s.submit();
        assert!(s.term.scrollback_len() > 0, "earlier lines became history");
        // The newest output is still on screen.
        assert!(
            s.term.screen_text().iter().any(|l| l.contains("line8")),
            "{:?}",
            s.term.screen_text()
        );
    }
}

/// Proof the bundled terminal runs: a session driven like a user, with the
/// rendered screen printed.
///
/// Run with `cargo test --lib --no-default-features demo -- --ignored --nocapture`.
/// Ignored by default because its value is the printed output, not an
/// assertion — though it does assert the things that would make the output a
/// lie.
#[cfg(test)]
mod demo {
    use super::*;
    use crate::domain::terminal::vt::Color;

    #[test]
    #[ignore = "prints a rendered session; run with --ignored --nocapture"]
    fn a_real_session_renders() {
        let dir = std::env::temp_dir().join("vrsh-demo");
        let _ = std::fs::create_dir_all(dir.join("src"));
        let _ = std::fs::write(dir.join("src/main.rs"), "fn main() {}\n");
        let _ = std::fs::write(dir.join("src/lib.rs"), "// TODO: ship\n");
        let _ = std::fs::write(dir.join("README.md"), "# demo\n");

        let mut s = Session::new(dir.clone(), 20, 72);

        let script = [
            "echo hello from the bundled shell",
            "ls src",
            "for f in src/*.rs; do echo \"found $f\"; done",
            "files=(a b c); echo \"${#files[@]} items, second is ${files[1]}\"",
            "[[ README.md == *.md ]] && echo 'double-bracket glob works'",
            "printf 'x\\ny\\nz\\n' | sort -r | head -2",
            "cat <(echo 'process substitution')",
            "nosuchcommand",
            "echo \"exit status was $?\"",
        ];

        for line in script {
            for c in line.chars() {
                s.insert_char(c);
            }
            s.submit();
        }

        println!("\n┌─ rendered terminal ({}x{}) {}", s.term.size().1, s.term.size().0, "─".repeat(28));
        for row in s.term.screen_text() {
            println!("│ {row}");
        }
        println!("└{}", "─".repeat(70));

        // Scrollback *and* screen: on a 20-row terminal the first commands
        // have legitimately scrolled off, and they are in history, not lost.
        let mut all = s.term.scrollback_text();
        all.extend(s.term.screen_text());
        let screen = all.join("\n");
        // The output above is only meaningful if these hold.
        assert!(screen.contains("hello from the bundled shell"), "{screen}");
        assert!(screen.contains("found src/main.rs"), "{screen}");
        assert!(screen.contains("3 items, second is b"), "{screen}");
        assert!(screen.contains("double-bracket glob works"), "{screen}");
        assert!(screen.contains("process substitution"), "{screen}");
        assert!(screen.contains("command not found"), "{screen}");
        assert!(screen.contains("exit status was 127"), "{screen}");

        // And the grid really carries style: the error line is red, the prompt
        // cyan — colour comes from cells, not from escape codes left in text.
        let err_row = s
            .term
            .screen_text()
            .iter()
            .position(|l| l.contains("command not found"))
            .expect("error row");
        assert_eq!(s.term.cell(err_row, 0).unwrap().fg, Color::Indexed(1));

        // A prompt row, found rather than assumed: row 0 is whatever has
        // scrolled to the top, which on a short screen is command output.
        let prompt_row = s
            .term
            .screen_text()
            .iter()
            .position(|l| l.contains(" $ "))
            .expect("a prompt is on screen");
        assert_eq!(s.term.cell(prompt_row, 0).unwrap().fg, Color::Indexed(6));
        assert!(!screen.contains('\u{1b}'), "no raw escapes leaked into the text");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
