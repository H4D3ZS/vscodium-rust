//! The terminal emulator: escape sequences in, a grid of cells out.
//!
//! This is the difference between a log of lines and a terminal. `cargo`'s
//! progress bar, `git log`'s pager, `htop`, a spinner — all of them move the
//! cursor, set colours, erase parts of the screen and scroll a region. Without
//! an emulator they render as a wall of `[2K[1G` garbage.
//!
//! Ours, in Rust, bundled: the grid behaves identically on macOS, Linux and
//! Windows because it *is* the same code, rather than being whatever terminal
//! the host happened to provide. That is the whole argument for writing it —
//! the cross-platform differences in a terminal come from the host's emulator
//! and its PTY, and owning the emulator removes the first half outright.
//!
//! Scope: the subset real programs emit — SGR colours and attributes, cursor
//! addressing, erase, insert/delete, scroll regions, the alternate screen,
//! tabs, and OSC window titles. Not sixel graphics, not double-width line
//! modes, not mouse reporting yet.
//!
//! The parser is a state machine rather than a regex sweep, because escape
//! sequences arrive split across reads: `\x1b[3` can end one chunk and `1m`
//! begin the next, and a parser that re-scans from the start of a buffer gets
//! that wrong in a way that only shows up under load.

/// A colour, kept as written so the renderer decides the palette.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Color {
    #[default]
    Default,
    /// The 16 ANSI colours, 0–15.
    Indexed(u8),
    /// 256-colour palette.
    Palette(u8),
    Rgb(u8, u8, u8),
}

/// Character attributes, packed into one byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Attrs(u8);

impl Attrs {
    pub const BOLD: u8 = 1 << 0;
    pub const DIM: u8 = 1 << 1;
    pub const ITALIC: u8 = 1 << 2;
    pub const UNDERLINE: u8 = 1 << 3;
    pub const BLINK: u8 = 1 << 4;
    pub const REVERSE: u8 = 1 << 5;
    pub const HIDDEN: u8 = 1 << 6;
    pub const STRIKE: u8 = 1 << 7;

    pub fn has(self, flag: u8) -> bool {
        self.0 & flag != 0
    }
    fn set(&mut self, flag: u8) {
        self.0 |= flag;
    }
    fn clear(&mut self, flag: u8) {
        self.0 &= !flag;
    }
    pub fn bits(self) -> u8 {
        self.0
    }
}

/// One character cell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell {
    pub ch: char,
    pub fg: Color,
    pub bg: Color,
    pub attrs: Attrs,
}

impl Default for Cell {
    fn default() -> Self {
        Self {
            ch: ' ',
            fg: Color::Default,
            bg: Color::Default,
            attrs: Attrs::default(),
        }
    }
}

impl Cell {
    fn blank(style: &Style) -> Self {
        Self {
            ch: ' ',
            // Erased cells keep the current background, which is how a program
            // paints a coloured bar.
            fg: Color::Default,
            bg: style.bg,
            attrs: Attrs::default(),
        }
    }
}

/// The pen: what the next character will look like.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Style {
    fg: Color,
    bg: Color,
    attrs: Attrs,
}

/// Parser state. Escape sequences arrive in pieces, so this has to persist
/// between chunks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Ground,
    Escape,
    /// `ESC [` — collecting parameters.
    Csi,
    /// `ESC ]` — an operating-system command, terminated by BEL or ST.
    Osc,
    /// Inside a sequence we do not implement; swallow to its terminator.
    Ignore,
}

/// Maximum scrollback lines kept.
pub const MAX_SCROLLBACK: usize = 5_000;

/// How many lines to drop at once when scrollback is full, so trimming is
/// amortised instead of a memmove per line.
const SCROLLBACK_TRIM: usize = 500;

/// Cap on an escape sequence's parameter text, so a malformed stream cannot
/// grow the buffer without bound.
const MAX_SEQUENCE: usize = 256;

/// A terminal screen.
pub struct Terminal {
    rows: usize,
    cols: usize,
    /// Row-major, `rows * cols`.
    grid: Vec<Cell>,
    /// Lines that scrolled off the top.
    scrollback: Vec<Vec<Cell>>,
    cursor_row: usize,
    cursor_col: usize,
    saved_cursor: (usize, usize),
    style: Style,
    saved_style: Style,
    /// Scroll region, inclusive, as `DECSTBM` sets it.
    scroll_top: usize,
    scroll_bottom: usize,
    pub cursor_visible: bool,
    /// Set when the cursor is past the last column, so the wrap happens on the
    /// *next* character — otherwise writing exactly `cols` characters scrolls
    /// one line too early.
    wrap_pending: bool,
    state: State,
    /// Parameter and intermediate bytes of the sequence being parsed.
    sequence: String,
    /// Window title from OSC 0/2.
    pub title: String,
    /// The alternate screen, saved while it is active.
    alternate: Option<Box<AltScreen>>,
    /// Incomplete UTF-8 carried between chunks.
    partial: Vec<u8>,
    /// Columns where a tab stops.
    tab_width: usize,
}

struct AltScreen {
    grid: Vec<Cell>,
    cursor: (usize, usize),
    style: Style,
}

impl Terminal {
    pub fn new(rows: usize, cols: usize) -> Self {
        let rows = rows.max(1);
        let cols = cols.max(1);
        Self {
            rows,
            cols,
            grid: vec![Cell::default(); rows * cols],
            scrollback: Vec::new(),
            cursor_row: 0,
            cursor_col: 0,
            saved_cursor: (0, 0),
            style: Style::default(),
            saved_style: Style::default(),
            scroll_top: 0,
            scroll_bottom: rows - 1,
            cursor_visible: true,
            wrap_pending: false,
            state: State::Ground,
            sequence: String::new(),
            title: String::new(),
            alternate: None,
            partial: Vec::new(),
            tab_width: 8,
        }
    }

    pub fn size(&self) -> (usize, usize) {
        (self.rows, self.cols)
    }

    pub fn cursor(&self) -> (usize, usize) {
        (self.cursor_row, self.cursor_col)
    }

    pub fn cell(&self, row: usize, col: usize) -> Option<&Cell> {
        if row >= self.rows || col >= self.cols {
            return None;
        }
        self.grid.get(row * self.cols + col)
    }

    /// One row as text, trailing blanks trimmed — what a test or a copy-to-
    /// clipboard wants.
    pub fn row_text(&self, row: usize) -> String {
        if row >= self.rows {
            return String::new();
        }
        let start = row * self.cols;
        let line: String = self.grid[start..start + self.cols]
            .iter()
            .map(|c| c.ch)
            .collect();
        line.trim_end().to_string()
    }

    /// Every visible row.
    pub fn screen_text(&self) -> Vec<String> {
        (0..self.rows).map(|r| self.row_text(r)).collect()
    }

    pub fn scrollback_len(&self) -> usize {
        self.scrollback.len()
    }

    pub fn scrollback_text(&self) -> Vec<String> {
        self.scrollback_tail_text(usize::MAX)
    }

    /// Only the last `max` scrollback rows, so a caller that shows a tail does
    /// not pay for the whole history.
    pub fn scrollback_tail_text(&self, max: usize) -> Vec<String> {
        self.scrollback
            .iter()
            .skip(self.scrollback.len().saturating_sub(max))
            .map(|row| {
                row.iter()
                    .map(|c| c.ch)
                    .collect::<String>()
                    .trim_end()
                    .to_string()
            })
            .collect()
    }

    pub fn in_alternate_screen(&self) -> bool {
        self.alternate.is_some()
    }

    /// Resize, keeping the cursor on screen.
    ///
    /// Content is preserved by position rather than reflowed: reflowing needs
    /// to know which lines were soft-wrapped, which this grid does not record.
    /// Truncating silently would lose a build log, so rows that fall off the
    /// top go to scrollback.
    pub fn resize(&mut self, rows: usize, cols: usize) {
        let rows = rows.max(1);
        let cols = cols.max(1);
        if rows == self.rows && cols == self.cols {
            return;
        }
        let mut next = vec![Cell::default(); rows * cols];
        // Keep the bottom of the screen, which is where the prompt is.
        let keep = rows.min(self.rows);
        let first_src = self.rows - keep;
        for r in 0..first_src {
            let start = r * self.cols;
            self.scrollback.push(self.grid[start..start + self.cols].to_vec());
        }
        for r in 0..keep {
            for c in 0..cols.min(self.cols) {
                next[r * cols + c] = self.grid[(first_src + r) * self.cols + c];
            }
        }
        self.trim_scrollback();
        self.grid = next;
        self.rows = rows;
        self.cols = cols;
        self.scroll_top = 0;
        self.scroll_bottom = rows - 1;
        self.cursor_row = self.cursor_row.min(rows - 1);
        self.cursor_col = self.cursor_col.min(cols - 1);
        self.wrap_pending = false;
    }

    /// Feed output from the shell or a child process.
    ///
    /// Any split point is safe, including inside an escape sequence or a
    /// multi-byte character.
    pub fn feed(&mut self, bytes: &[u8]) {
        // Fast path: terminal output is overwhelmingly ASCII, and the general
        // path allocates a `String` copy of every chunk before iterating it.
        // Skipping that copy is most of the cost of a build log.
        if self.partial.is_empty() && bytes.is_ascii() {
            for &b in bytes {
                self.feed_char(b as char);
            }
            return;
        }
        let decoded = self.decode(bytes);
        for c in decoded.chars() {
            self.feed_char(c);
        }
    }

    pub fn feed_str(&mut self, s: &str) {
        for c in s.chars() {
            self.feed_char(c);
        }
    }

    /// Incremental UTF-8, carrying an incomplete trailing sequence.
    fn decode(&mut self, bytes: &[u8]) -> String {
        let joined: Vec<u8> = if self.partial.is_empty() {
            bytes.to_vec()
        } else {
            let mut v = std::mem::take(&mut self.partial);
            v.extend_from_slice(bytes);
            v
        };
        match std::str::from_utf8(&joined) {
            Ok(s) => s.to_string(),
            Err(e) => {
                let good = e.valid_up_to();
                let mut out = String::from_utf8_lossy(&joined[..good]).into_owned();
                match e.error_len() {
                    // Invalid, not incomplete: emit a replacement and move on
                    // rather than stalling the stream on a bad byte.
                    Some(_) => {
                        out.push_str(&String::from_utf8_lossy(&joined[good..]));
                    }
                    None => {
                        let tail = &joined[good..];
                        if tail.len() < 4 {
                            self.partial.extend_from_slice(tail);
                        } else {
                            out.push_str(&String::from_utf8_lossy(tail));
                        }
                    }
                }
                out
            }
        }
    }

    fn feed_char(&mut self, c: char) {
        match self.state {
            State::Ground => self.ground(c),
            State::Escape => self.escape(c),
            State::Csi => self.csi(c),
            State::Osc => self.osc(c),
            State::Ignore => {
                // Swallow until the sequence ends.
                if c == '\u{1b}' {
                    self.state = State::Escape;
                } else if c.is_ascii_alphabetic() || c == '\u{7}' {
                    self.state = State::Ground;
                }
            }
        }
    }

    fn ground(&mut self, c: char) {
        match c {
            '\u{1b}' => {
                self.state = State::Escape;
                self.sequence.clear();
            }
            '\r' => {
                self.cursor_col = 0;
                self.wrap_pending = false;
            }
            '\n' | '\u{b}' | '\u{c}' => self.line_feed(),
            '\u{8}' => {
                // Backspace moves the cursor; it does not erase. A program that
                // wants to erase sends `\b \b`.
                if self.wrap_pending {
                    self.wrap_pending = false;
                } else if self.cursor_col > 0 {
                    self.cursor_col -= 1;
                }
            }
            '\t' => {
                let next = ((self.cursor_col / self.tab_width) + 1) * self.tab_width;
                self.cursor_col = next.min(self.cols - 1);
                self.wrap_pending = false;
            }
            // Bell and the remaining C0 controls are not text.
            '\u{7}' => {}
            c if (c as u32) < 0x20 => {}
            c => self.put(c),
        }
    }

    fn put(&mut self, c: char) {
        if self.wrap_pending {
            self.cursor_col = 0;
            self.line_feed();
            self.wrap_pending = false;
        }
        let idx = self.cursor_row * self.cols + self.cursor_col;
        // The cursor is clamped on every move, so this is in range; indexing
        // directly avoids an `Option` check per character of output.
        debug_assert!(idx < self.grid.len());
        if idx < self.grid.len() {
            self.grid[idx] = Cell {
                ch: c,
                fg: self.style.fg,
                bg: self.style.bg,
                attrs: self.style.attrs,
            };
        }
        if self.cursor_col + 1 >= self.cols {
            // Defer the wrap: writing exactly `cols` characters must not
            // scroll until the next character arrives.
            self.wrap_pending = true;
        } else {
            self.cursor_col += 1;
        }
    }

    fn line_feed(&mut self) {
        if self.cursor_row == self.scroll_bottom {
            self.scroll_up(1);
        } else if self.cursor_row + 1 < self.rows {
            self.cursor_row += 1;
        }
        self.wrap_pending = false;
    }

    /// Scroll the region up, pushing the top line to scrollback when the region
    /// is the whole screen.
    fn scroll_up(&mut self, n: usize) {
        let n = n.min(self.scroll_bottom - self.scroll_top + 1);
        let full_screen = self.scroll_top == 0 && self.scroll_bottom == self.rows - 1;
        for _ in 0..n {
            let start = self.scroll_top * self.cols;
            if full_screen {
                // Only a full-screen scroll is history; a region scroll is a
                // program repainting part of the screen.
                self.scrollback
                    .push(self.grid[start..start + self.cols].to_vec());
            }
            // Shift the region up by one row.
            let from = (self.scroll_top + 1) * self.cols;
            let to = (self.scroll_bottom + 1) * self.cols;
            self.grid.copy_within(from..to, start);
            let last = self.scroll_bottom * self.cols;
            let blank = Cell::blank(&self.style);
            for c in 0..self.cols {
                self.grid[last + c] = blank;
            }
        }
        self.trim_scrollback();
    }

    fn scroll_down(&mut self, n: usize) {
        let n = n.min(self.scroll_bottom - self.scroll_top + 1);
        for _ in 0..n {
            let start = self.scroll_top * self.cols;
            let from = start;
            let to = self.scroll_bottom * self.cols;
            self.grid.copy_within(from..to, start + self.cols);
            let blank = Cell::blank(&self.style);
            for c in 0..self.cols {
                self.grid[start + c] = blank;
            }
        }
    }

    fn trim_scrollback(&mut self) {
        if self.scrollback.len() > MAX_SCROLLBACK {
            let excess = self.scrollback.len() - MAX_SCROLLBACK + SCROLLBACK_TRIM;
            let excess = excess.min(self.scrollback.len());
            self.scrollback.drain(0..excess);
        }
    }

    fn escape(&mut self, c: char) {
        match c {
            '[' => {
                self.state = State::Csi;
                self.sequence.clear();
            }
            ']' => {
                self.state = State::Osc;
                self.sequence.clear();
            }
            // DECSC / DECRC — save and restore the cursor *and* the pen.
            '7' => {
                self.saved_cursor = (self.cursor_row, self.cursor_col);
                self.saved_style = self.style;
                self.state = State::Ground;
            }
            '8' => {
                let (r, c2) = self.saved_cursor;
                self.cursor_row = r.min(self.rows - 1);
                self.cursor_col = c2.min(self.cols - 1);
                self.style = self.saved_style;
                self.state = State::Ground;
            }
            // RI — reverse index.
            'M' => {
                if self.cursor_row == self.scroll_top {
                    self.scroll_down(1);
                } else if self.cursor_row > 0 {
                    self.cursor_row -= 1;
                }
                self.state = State::Ground;
            }
            // NEL — next line.
            'E' => {
                self.cursor_col = 0;
                self.line_feed();
                self.state = State::Ground;
            }
            // RIS — full reset.
            'c' => {
                let (r, c2) = (self.rows, self.cols);
                *self = Terminal::new(r, c2);
            }
            // Character-set selection and the like: two-character sequences to
            // swallow whole.
            '(' | ')' | '*' | '+' | '#' | '%' => self.state = State::Ignore,
            _ => self.state = State::Ground,
        }
    }

    fn csi(&mut self, c: char) {
        // Parameters, then one final byte.
        if c.is_ascii_digit() || c == ';' || c == '?' || c == ':' || c == ' ' || c == '>' {
            if self.sequence.len() < MAX_SEQUENCE {
                self.sequence.push(c);
            }
            return;
        }
        let params = std::mem::take(&mut self.sequence);
        self.state = State::Ground;
        self.apply_csi(&params, c);
    }

    fn osc(&mut self, c: char) {
        // Terminated by BEL or by ST (`ESC \`).
        if c == '\u{7}' {
            let seq = std::mem::take(&mut self.sequence);
            self.apply_osc(&seq);
            self.state = State::Ground;
            return;
        }
        if c == '\u{1b}' {
            // Expect the `\` of ST next; treat the sequence as finished.
            let seq = std::mem::take(&mut self.sequence);
            self.apply_osc(&seq);
            self.state = State::Escape;
            return;
        }
        if self.sequence.len() < MAX_SEQUENCE {
            self.sequence.push(c);
        }
    }

    fn apply_osc(&mut self, seq: &str) {
        // `0;title` and `2;title` both set the window title.
        if let Some((kind, text)) = seq.split_once(';') {
            if matches!(kind, "0" | "2") {
                self.title = text.to_string();
            }
        }
    }

    fn apply_csi(&mut self, params: &str, final_byte: char) {
        let private = params.starts_with('?');
        let cleaned = params.trim_start_matches('?');
        let nums: Vec<usize> = cleaned
            .split(';')
            .map(|p| p.trim().parse::<usize>().unwrap_or(0))
            .collect();
        let first = nums.first().copied().unwrap_or(0);
        // Most cursor movements default to 1 when the parameter is absent or 0.
        let count = first.max(1);

        match final_byte {
            // Cursor up/down/forward/back.
            'A' => self.cursor_row = self.cursor_row.saturating_sub(count),
            'B' => self.cursor_row = (self.cursor_row + count).min(self.rows - 1),
            'C' => {
                self.cursor_col = (self.cursor_col + count).min(self.cols - 1);
                self.wrap_pending = false;
            }
            'D' => {
                self.cursor_col = self.cursor_col.saturating_sub(count);
                self.wrap_pending = false;
            }
            // CNL / CPL — next/previous line, column 0.
            'E' => {
                self.cursor_row = (self.cursor_row + count).min(self.rows - 1);
                self.cursor_col = 0;
            }
            'F' => {
                self.cursor_row = self.cursor_row.saturating_sub(count);
                self.cursor_col = 0;
            }
            // CHA — absolute column, 1-based on the wire.
            'G' => {
                self.cursor_col = count.saturating_sub(1).min(self.cols - 1);
                self.wrap_pending = false;
            }
            // CUP / HVP — absolute position.
            'H' | 'f' => {
                let row = nums.first().copied().unwrap_or(1).max(1);
                let col = nums.get(1).copied().unwrap_or(1).max(1);
                self.cursor_row = (row - 1).min(self.rows - 1);
                self.cursor_col = (col - 1).min(self.cols - 1);
                self.wrap_pending = false;
            }
            // CBT/CHT — tab stops.
            'I' => {
                for _ in 0..count {
                    let next = ((self.cursor_col / self.tab_width) + 1) * self.tab_width;
                    self.cursor_col = next.min(self.cols - 1);
                }
            }
            'Z' => {
                for _ in 0..count {
                    self.cursor_col = (self.cursor_col / self.tab_width) * self.tab_width;
                    self.cursor_col = self.cursor_col.saturating_sub(1);
                }
            }
            // ED — erase in display.
            'J' => self.erase_display(first),
            // EL — erase in line.
            'K' => self.erase_line(first),
            // IL / DL — insert/delete lines in the scroll region.
            'L' => self.insert_lines(count),
            'M' => self.delete_lines(count),
            // DCH — delete characters.
            'P' => self.delete_chars(count),
            // SU / SD — scroll the region.
            'S' => self.scroll_up(count),
            'T' => self.scroll_down(count),
            // ICH — insert blanks.
            '@' => self.insert_chars(count),
            // ECH — erase characters in place.
            'X' => {
                let blank = Cell::blank(&self.style);
                let start = self.cursor_row * self.cols + self.cursor_col;
                let end = (start + count).min((self.cursor_row + 1) * self.cols);
                for i in start..end {
                    self.grid[i] = blank;
                }
            }
            // VPA — absolute row.
            'd' => self.cursor_row = count.saturating_sub(1).min(self.rows - 1),
            // SGR — colours and attributes.
            'm' => self.apply_sgr(&nums, cleaned),
            // DECSTBM — set the scroll region.
            'r' => {
                let top = nums.first().copied().unwrap_or(1).max(1) - 1;
                let bottom = nums
                    .get(1)
                    .copied()
                    .filter(|b| *b > 0)
                    .unwrap_or(self.rows)
                    - 1;
                if top < bottom && bottom < self.rows {
                    self.scroll_top = top;
                    self.scroll_bottom = bottom;
                    // Setting the region homes the cursor, per DEC.
                    self.cursor_row = top;
                    self.cursor_col = 0;
                }
            }
            // DECSET / DECRST — the private modes that matter.
            'h' | 'l' => {
                let set = final_byte == 'h';
                if private {
                    for n in &nums {
                        match n {
                            // Cursor visibility.
                            25 => self.cursor_visible = set,
                            // The alternate screen, which is how a full-screen
                            // program leaves the scrollback intact.
                            1047 | 1049 | 47 => {
                                if set {
                                    self.enter_alternate();
                                } else {
                                    self.leave_alternate();
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            // Save/restore cursor, the CSI spelling.
            's' => self.saved_cursor = (self.cursor_row, self.cursor_col),
            'u' => {
                let (r, c) = self.saved_cursor;
                self.cursor_row = r.min(self.rows - 1);
                self.cursor_col = c.min(self.cols - 1);
            }
            _ => {}
        }
    }

    fn enter_alternate(&mut self) {
        if self.alternate.is_some() {
            return;
        }
        self.alternate = Some(Box::new(AltScreen {
            grid: self.grid.clone(),
            cursor: (self.cursor_row, self.cursor_col),
            style: self.style,
        }));
        let blank = Cell::default();
        self.grid.iter_mut().for_each(|c| *c = blank);
        self.cursor_row = 0;
        self.cursor_col = 0;
    }

    fn leave_alternate(&mut self) {
        if let Some(alt) = self.alternate.take() {
            self.grid = alt.grid;
            self.cursor_row = alt.cursor.0.min(self.rows - 1);
            self.cursor_col = alt.cursor.1.min(self.cols - 1);
            self.style = alt.style;
        }
    }

    fn erase_display(&mut self, mode: usize) {
        let blank = Cell::blank(&self.style);
        let cursor = self.cursor_row * self.cols + self.cursor_col;
        match mode {
            // To the end of the screen.
            0 => {
                for i in cursor..self.grid.len() {
                    self.grid[i] = blank;
                }
            }
            // To the beginning.
            1 => {
                for i in 0..=cursor.min(self.grid.len() - 1) {
                    self.grid[i] = blank;
                }
            }
            // Everything. `3` also clears scrollback.
            2 | 3 => {
                self.grid.iter_mut().for_each(|c| *c = blank);
                if mode == 3 {
                    self.scrollback.clear();
                }
            }
            _ => {}
        }
    }

    fn erase_line(&mut self, mode: usize) {
        let blank = Cell::blank(&self.style);
        let row_start = self.cursor_row * self.cols;
        let (from, to) = match mode {
            0 => (row_start + self.cursor_col, row_start + self.cols),
            1 => (row_start, row_start + self.cursor_col + 1),
            2 => (row_start, row_start + self.cols),
            _ => return,
        };
        for i in from..to.min(self.grid.len()) {
            self.grid[i] = blank;
        }
    }

    fn insert_lines(&mut self, n: usize) {
        if self.cursor_row < self.scroll_top || self.cursor_row > self.scroll_bottom {
            return;
        }
        let blank = Cell::blank(&self.style);
        for _ in 0..n {
            let start = self.cursor_row * self.cols;
            let end = self.scroll_bottom * self.cols;
            self.grid.copy_within(start..end, start + self.cols);
            for c in 0..self.cols {
                self.grid[start + c] = blank;
            }
        }
    }

    fn delete_lines(&mut self, n: usize) {
        if self.cursor_row < self.scroll_top || self.cursor_row > self.scroll_bottom {
            return;
        }
        let blank = Cell::blank(&self.style);
        for _ in 0..n {
            let start = self.cursor_row * self.cols;
            let from = start + self.cols;
            let to = (self.scroll_bottom + 1) * self.cols;
            if from <= to {
                self.grid.copy_within(from..to, start);
            }
            let last = self.scroll_bottom * self.cols;
            for c in 0..self.cols {
                self.grid[last + c] = blank;
            }
        }
    }

    fn delete_chars(&mut self, n: usize) {
        let row_start = self.cursor_row * self.cols;
        let col = self.cursor_col;
        let n = n.min(self.cols - col);
        let blank = Cell::blank(&self.style);
        for i in col..self.cols {
            let src = i + n;
            self.grid[row_start + i] = if src < self.cols {
                self.grid[row_start + src]
            } else {
                blank
            };
        }
    }

    fn insert_chars(&mut self, n: usize) {
        let row_start = self.cursor_row * self.cols;
        let col = self.cursor_col;
        let n = n.min(self.cols - col);
        let blank = Cell::blank(&self.style);
        for i in (col..self.cols).rev() {
            self.grid[row_start + i] = if i >= col + n {
                self.grid[row_start + i - n]
            } else {
                blank
            };
        }
    }

    fn apply_sgr(&mut self, nums: &[usize], raw: &str) {
        // An empty SGR is a reset.
        if raw.is_empty() {
            self.style = Style::default();
            return;
        }
        let mut i = 0usize;
        while i < nums.len() {
            let n = nums[i];
            match n {
                0 => self.style = Style::default(),
                1 => self.style.attrs.set(Attrs::BOLD),
                2 => self.style.attrs.set(Attrs::DIM),
                3 => self.style.attrs.set(Attrs::ITALIC),
                4 => self.style.attrs.set(Attrs::UNDERLINE),
                5 => self.style.attrs.set(Attrs::BLINK),
                7 => self.style.attrs.set(Attrs::REVERSE),
                8 => self.style.attrs.set(Attrs::HIDDEN),
                9 => self.style.attrs.set(Attrs::STRIKE),
                21 | 22 => {
                    self.style.attrs.clear(Attrs::BOLD);
                    self.style.attrs.clear(Attrs::DIM);
                }
                23 => self.style.attrs.clear(Attrs::ITALIC),
                24 => self.style.attrs.clear(Attrs::UNDERLINE),
                25 => self.style.attrs.clear(Attrs::BLINK),
                27 => self.style.attrs.clear(Attrs::REVERSE),
                28 => self.style.attrs.clear(Attrs::HIDDEN),
                29 => self.style.attrs.clear(Attrs::STRIKE),
                30..=37 => self.style.fg = Color::Indexed((n - 30) as u8),
                39 => self.style.fg = Color::Default,
                40..=47 => self.style.bg = Color::Indexed((n - 40) as u8),
                49 => self.style.bg = Color::Default,
                // Bright variants.
                90..=97 => self.style.fg = Color::Indexed((n - 90 + 8) as u8),
                100..=107 => self.style.bg = Color::Indexed((n - 100 + 8) as u8),
                // Extended colour: `38;5;n` palette or `38;2;r;g;b` truecolor.
                38 | 48 => {
                    let is_fg = n == 38;
                    match nums.get(i + 1).copied() {
                        Some(5) => {
                            let idx = nums.get(i + 2).copied().unwrap_or(0) as u8;
                            if is_fg {
                                self.style.fg = Color::Palette(idx);
                            } else {
                                self.style.bg = Color::Palette(idx);
                            }
                            i += 2;
                        }
                        Some(2) => {
                            let r = nums.get(i + 2).copied().unwrap_or(0) as u8;
                            let g = nums.get(i + 3).copied().unwrap_or(0) as u8;
                            let b = nums.get(i + 4).copied().unwrap_or(0) as u8;
                            if is_fg {
                                self.style.fg = Color::Rgb(r, g, b);
                            } else {
                                self.style.bg = Color::Rgb(r, g, b);
                            }
                            i += 4;
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
            i += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn term(rows: usize, cols: usize, input: &str) -> Terminal {
        let mut t = Terminal::new(rows, cols);
        t.feed_str(input);
        t
    }

    #[test]
    fn plain_text_lands_on_the_grid() {
        let t = term(3, 10, "hello");
        assert_eq!(t.row_text(0), "hello");
        assert_eq!(t.cursor(), (0, 5));
    }

    #[test]
    fn newline_and_carriage_return_are_separate_movements() {
        // `\r` returns to column 0 without a new line — the basis of every
        // progress bar.
        let t = term(3, 10, "abc\rX");
        assert_eq!(t.row_text(0), "Xbc");
        // A bare line feed moves down and *keeps the column*, exactly as a
        // real terminal does: `printf 'a\nb'` prints `a` then ` b`. Programs
        // that want a new line at column 0 send CRLF, which is why every other
        // fixture here does.
        let t = term(3, 10, "a\nb");
        assert_eq!(t.row_text(0), "a");
        assert_eq!(t.row_text(1), " b");
        assert_eq!(t.cursor(), (1, 2));

        let t = term(3, 10, "a\r\nb");
        assert_eq!(t.row_text(1), "b");
        assert_eq!(t.cursor(), (1, 1));
    }

    #[test]
    fn writing_exactly_one_line_wide_does_not_scroll_early() {
        // The deferred-wrap rule: filling the last column leaves the cursor
        // there, and only the *next* character wraps. Without it, a line of
        // exactly `cols` characters scrolls one line too soon and the top line
        // of every full-width output is lost.
        let mut t = Terminal::new(2, 5);
        t.feed_str("abcde");
        assert_eq!(t.row_text(0), "abcde");
        assert_eq!(t.cursor(), (0, 4), "still on the last column");
        assert_eq!(t.scrollback_len(), 0, "nothing scrolled yet");

        t.feed_str("f");
        assert_eq!(t.row_text(1), "f");
        assert_eq!(t.cursor(), (1, 1));
    }

    #[test]
    fn backspace_moves_without_erasing() {
        // Backspace is a movement; `\b \b` is how a program erases.
        let t = term(2, 10, "abc\u{8}");
        assert_eq!(t.row_text(0), "abc");
        assert_eq!(t.cursor(), (0, 2));

        let t = term(2, 10, "abc\u{8} \u{8}");
        assert_eq!(t.row_text(0), "ab");
    }

    #[test]
    fn tabs_advance_to_the_next_stop() {
        let t = term(2, 40, "a\tb");
        assert_eq!(t.row_text(0), "a       b");
        let t = term(2, 40, "12345678\tx");
        assert_eq!(t.cursor().1, 17);
    }

    #[test]
    fn cursor_movement_sequences() {
        // CUP is 1-based on the wire and 0-based in the grid.
        let t = term(5, 20, "\x1b[3;5Hx");
        assert_eq!(t.cell(2, 4).unwrap().ch, 'x');

        // Up/down/forward/back, defaulting to 1.
        let mut t = Terminal::new(5, 20);
        t.feed_str("\x1b[3;5H");
        t.feed_str("\x1b[A");
        assert_eq!(t.cursor(), (1, 4));
        t.feed_str("\x1b[2B");
        assert_eq!(t.cursor(), (3, 4));
        t.feed_str("\x1b[3C");
        assert_eq!(t.cursor(), (3, 7));
        t.feed_str("\x1b[2D");
        assert_eq!(t.cursor(), (3, 5));

        // CHA — absolute column, which `\x1b[1G` uses to return to the start.
        t.feed_str("\x1b[1G");
        assert_eq!(t.cursor(), (3, 0));
    }

    #[test]
    fn movement_is_clamped_to_the_screen() {
        // A program that moves up from the top row must not underflow.
        let mut t = Terminal::new(3, 5);
        t.feed_str("\x1b[99A\x1b[99D");
        assert_eq!(t.cursor(), (0, 0));
        t.feed_str("\x1b[99B\x1b[99C");
        assert_eq!(t.cursor(), (2, 4));
        t.feed_str("\x1b[999;999H");
        assert_eq!(t.cursor(), (2, 4));
    }

    #[test]
    fn erase_in_line_covers_all_three_modes() {
        // `\x1b[2K\x1b[1G` is the standard "redraw this line" pair.
        let mut t = Terminal::new(2, 10);
        t.feed_str("abcdefghij\x1b[1;5H\x1b[0K");
        assert_eq!(t.row_text(0), "abcd", "to end of line");

        let mut t = Terminal::new(2, 10);
        t.feed_str("abcdefghij\x1b[1;5H\x1b[1K");
        assert_eq!(t.row_text(0), "     fghij", "to start of line");

        let mut t = Terminal::new(2, 10);
        t.feed_str("abcdefghij\x1b[2K");
        assert_eq!(t.row_text(0), "", "whole line");
    }

    #[test]
    fn erase_in_display_covers_its_modes() {
        let mut t = Terminal::new(3, 5);
        t.feed_str("aaaaa\r\nbbbbb\r\nccccc");
        t.feed_str("\x1b[2;3H\x1b[0J");
        assert_eq!(t.screen_text(), ["aaaaa", "bb", ""]);

        let mut t = Terminal::new(3, 5);
        t.feed_str("aaaaa\r\nbbbbb\r\nccccc\x1b[2;3H\x1b[1J");
        assert_eq!(t.row_text(0), "");
        assert_eq!(t.row_text(2), "ccccc");

        let mut t = Terminal::new(3, 5);
        t.feed_str("aaaaa\r\nbbbbb\x1b[2J");
        assert!(t.screen_text().iter().all(|l| l.is_empty()));
    }

    #[test]
    fn erase_mode_three_also_clears_scrollback() {
        let mut t = Terminal::new(2, 5);
        for i in 0..10 {
            t.feed_str(&format!("line{i}\r\n"));
        }
        assert!(t.scrollback_len() > 0);
        t.feed_str("\x1b[3J");
        assert_eq!(t.scrollback_len(), 0);
    }

    #[test]
    fn colours_and_attributes_are_recorded_per_cell() {
        let t = term(2, 20, "\x1b[31mred\x1b[0mplain");
        assert_eq!(t.cell(0, 0).unwrap().fg, Color::Indexed(1));
        assert_eq!(t.cell(0, 3).unwrap().fg, Color::Default);

        let t = term(2, 20, "\x1b[1;4;32mx");
        let c = t.cell(0, 0).unwrap();
        assert!(c.attrs.has(Attrs::BOLD));
        assert!(c.attrs.has(Attrs::UNDERLINE));
        assert_eq!(c.fg, Color::Indexed(2));

        // Bright colours via 90–97.
        let t = term(2, 20, "\x1b[91mx");
        assert_eq!(t.cell(0, 0).unwrap().fg, Color::Indexed(9));
    }

    #[test]
    fn extended_colour_in_both_forms() {
        // 256-colour and truecolor, as every modern tool emits.
        let t = term(2, 20, "\x1b[38;5;208mx");
        assert_eq!(t.cell(0, 0).unwrap().fg, Color::Palette(208));

        let t = term(2, 20, "\x1b[38;2;10;20;30mx");
        assert_eq!(t.cell(0, 0).unwrap().fg, Color::Rgb(10, 20, 30));

        let t = term(2, 20, "\x1b[48;2;1;2;3mx");
        assert_eq!(t.cell(0, 0).unwrap().bg, Color::Rgb(1, 2, 3));
    }

    #[test]
    fn a_bare_sgr_resets() {
        // `\x1b[m` with no parameters is the same as `\x1b[0m`.
        let mut t = Terminal::new(2, 10);
        t.feed_str("\x1b[31;1mx\x1b[my");
        assert_eq!(t.cell(0, 1).unwrap().fg, Color::Default);
        assert!(!t.cell(0, 1).unwrap().attrs.has(Attrs::BOLD));
    }

    #[test]
    fn attributes_can_be_turned_off_individually() {
        let mut t = Terminal::new(2, 10);
        t.feed_str("\x1b[1;4mA\x1b[24mB\x1b[22mC");
        assert!(t.cell(0, 0).unwrap().attrs.has(Attrs::UNDERLINE));
        assert!(!t.cell(0, 1).unwrap().attrs.has(Attrs::UNDERLINE));
        assert!(t.cell(0, 1).unwrap().attrs.has(Attrs::BOLD));
        assert!(!t.cell(0, 2).unwrap().attrs.has(Attrs::BOLD));
    }

    #[test]
    fn scrolling_pushes_lines_into_scrollback() {
        let mut t = Terminal::new(2, 10);
        t.feed_str("one\r\ntwo\r\nthree");
        assert_eq!(t.screen_text(), ["two", "three"]);
        assert_eq!(t.scrollback_text(), ["one"]);
    }

    #[test]
    fn a_scroll_region_scrolls_only_itself_and_is_not_history() {
        // A program repainting part of the screen must not pollute scrollback.
        let mut t = Terminal::new(4, 5);
        t.feed_str("r0\r\nr1\r\nr2\r\nr3");
        t.feed_str("\x1b[2;3r"); // region = rows 1..=2
        t.feed_str("\x1b[2;1Hx\r\ny\r\nz");
        // Row 0 and row 3 are untouched by the region's scrolling.
        assert_eq!(t.row_text(0), "r0");
        assert_eq!(t.row_text(3), "r3");
        assert_eq!(
            t.scrollback_len(),
            0,
            "scrolling inside a region is a repaint, not history"
        );
    }

    #[test]
    fn setting_a_scroll_region_homes_the_cursor() {
        let mut t = Terminal::new(6, 5);
        t.feed_str("\x1b[4;5H");
        t.feed_str("\x1b[2;5r");
        assert_eq!(t.cursor(), (1, 0));
    }

    #[test]
    fn insert_and_delete_lines_within_the_region() {
        let mut t = Terminal::new(3, 5);
        t.feed_str("aaa\r\nbbb\r\nccc");
        t.feed_str("\x1b[1;1H\x1b[1L");
        assert_eq!(t.screen_text(), ["", "aaa", "bbb"]);

        let mut t = Terminal::new(3, 5);
        t.feed_str("aaa\r\nbbb\r\nccc\x1b[1;1H\x1b[1M");
        assert_eq!(t.screen_text(), ["bbb", "ccc", ""]);
    }

    #[test]
    fn insert_and_delete_characters() {
        let mut t = Terminal::new(2, 6);
        t.feed_str("abcdef\x1b[1;3H\x1b[2P");
        assert_eq!(t.row_text(0), "abef");

        let mut t = Terminal::new(2, 6);
        t.feed_str("abcdef\x1b[1;3H\x1b[2@");
        assert_eq!(t.row_text(0), "ab  cd");
    }

    #[test]
    fn erase_characters_in_place() {
        let mut t = Terminal::new(2, 6);
        t.feed_str("abcdef\x1b[1;3H\x1b[2X");
        assert_eq!(t.row_text(0), "ab  ef");
    }

    #[test]
    fn save_and_restore_cursor_in_both_spellings() {
        let mut t = Terminal::new(5, 10);
        t.feed_str("\x1b[3;4H\x1b7\x1b[1;1H\x1b8");
        assert_eq!(t.cursor(), (2, 3));

        let mut t = Terminal::new(5, 10);
        t.feed_str("\x1b[3;4H\x1b[s\x1b[1;1H\x1b[u");
        assert_eq!(t.cursor(), (2, 3));
    }

    #[test]
    fn decsc_restores_the_pen_too() {
        // Saving the cursor saves the attributes with it, which is why a
        // program can paint, restore, and continue in its old colour.
        let mut t = Terminal::new(3, 10);
        t.feed_str("\x1b[31m\x1b7\x1b[0m\x1b8x");
        assert_eq!(t.cell(0, 0).unwrap().fg, Color::Indexed(1));
    }

    #[test]
    fn reverse_index_scrolls_down_at_the_top() {
        let mut t = Terminal::new(3, 5);
        t.feed_str("aaa\r\nbbb\r\nccc");
        t.feed_str("\x1b[1;1H\x1bM");
        assert_eq!(t.screen_text(), ["", "aaa", "bbb"]);
    }

    #[test]
    fn cursor_visibility_toggles() {
        let mut t = Terminal::new(2, 5);
        assert!(t.cursor_visible);
        t.feed_str("\x1b[?25l");
        assert!(!t.cursor_visible);
        t.feed_str("\x1b[?25h");
        assert!(t.cursor_visible);
    }

    #[test]
    fn the_alternate_screen_leaves_the_main_one_intact() {
        // How `less`, `vim` and `htop` avoid destroying your scrollback.
        let mut t = Terminal::new(2, 10);
        t.feed_str("important");
        t.feed_str("\x1b[?1049h");
        assert!(t.in_alternate_screen());
        assert_eq!(t.row_text(0), "", "the alternate screen starts blank");
        t.feed_str("full screen app");
        t.feed_str("\x1b[?1049l");
        assert!(!t.in_alternate_screen());
        assert_eq!(t.row_text(0), "important", "the main screen came back");
    }

    #[test]
    fn osc_sets_the_window_title() {
        let t = term(2, 10, "\x1b]0;my title\x07");
        assert_eq!(t.title, "my title");
        // `2;` is the other spelling, and ST terminates as well as BEL.
        let t = term(2, 10, "\x1b]2;other\x1b\\");
        assert_eq!(t.title, "other");
    }

    #[test]
    fn sequences_split_across_feeds_still_work() {
        // The reason this is a state machine: a read can end anywhere.
        let mut t = Terminal::new(3, 20);
        t.feed_str("\x1b");
        t.feed_str("[3");
        t.feed_str("1m");
        t.feed_str("red");
        assert_eq!(t.cell(0, 0).unwrap().fg, Color::Indexed(1));
        assert_eq!(t.row_text(0), "red");

        // And a cursor sequence split mid-parameter.
        let mut t = Terminal::new(5, 20);
        t.feed_str("\x1b[2");
        t.feed_str(";3H");
        t.feed_str("x");
        assert_eq!(t.cell(1, 2).unwrap().ch, 'x');
    }

    #[test]
    fn multibyte_characters_split_across_feeds_survive() {
        let mut t = Terminal::new(2, 10);
        let bytes = "héllo".as_bytes();
        for cut in 1..bytes.len() {
            let mut t2 = Terminal::new(2, 10);
            t2.feed(&bytes[..cut]);
            t2.feed(&bytes[cut..]);
            assert_eq!(t2.row_text(0), "héllo", "split at {cut}");
        }
        t.feed("🚀".as_bytes());
        assert_eq!(t.row_text(0), "🚀");
    }

    #[test]
    fn unknown_sequences_are_swallowed_not_printed() {
        // The failure mode this prevents: escape codes rendering as literal
        // garbage across the screen.
        let t = term(2, 20, "a\x1b[99999;1234zzb");
        assert!(!t.row_text(0).contains('['), "{}", t.row_text(0));
        assert!(!t.row_text(0).contains("1234"), "{}", t.row_text(0));

        // A charset-selection sequence takes one more byte and then stops.
        let t = term(2, 20, "\x1b(Bhello");
        assert_eq!(t.row_text(0), "hello");
    }

    #[test]
    fn a_malformed_sequence_cannot_grow_without_bound() {
        let mut t = Terminal::new(2, 10);
        t.feed_str("\x1b[");
        t.feed_str(&"1;".repeat(10_000));
        // Still parsing, but the buffer is capped.
        assert!(t.sequence.len() <= MAX_SEQUENCE);
        t.feed_str("m");
        t.feed_str("x");
        assert_eq!(t.row_text(0), "x", "and it recovers");
    }

    #[test]
    fn scrollback_is_capped() {
        let mut t = Terminal::new(2, 5);
        for i in 0..(MAX_SCROLLBACK + SCROLLBACK_TRIM + 100) {
            t.feed_str(&format!("{i}\r\n"));
        }
        assert!(t.scrollback_len() <= MAX_SCROLLBACK, "{}", t.scrollback_len());
    }

    #[test]
    fn resize_keeps_the_bottom_and_clamps_the_cursor() {
        let mut t = Terminal::new(4, 10);
        t.feed_str("r0\r\nr1\r\nr2\r\nr3");
        t.resize(2, 10);
        // The prompt is at the bottom, so that is what a shrink keeps.
        assert_eq!(t.screen_text(), ["r2", "r3"]);
        // And the lines that fell off are history, not lost.
        assert!(t.scrollback_text().contains(&"r0".to_string()));
        let (r, c) = t.cursor();
        assert!(r < 2 && c < 10);

        // Growing is safe too.
        t.resize(6, 20);
        assert_eq!(t.size(), (6, 20));
    }

    #[test]
    fn a_zero_sized_resize_is_clamped_rather_than_panicking() {
        let mut t = Terminal::new(3, 3);
        t.resize(0, 0);
        assert_eq!(t.size(), (1, 1));
        t.feed_str("x");
        assert_eq!(t.row_text(0), "x");
    }

    #[test]
    fn a_full_reset_clears_everything() {
        let mut t = Terminal::new(3, 10);
        t.feed_str("\x1b[31mstuff\x1b[?25l");
        t.feed_str("\x1bc");
        assert!(t.cursor_visible);
        assert_eq!(t.cursor(), (0, 0));
        assert!(t.screen_text().iter().all(|l| l.is_empty()));
    }

    #[test]
    fn a_progress_bar_redraws_in_place() {
        // The real sequence `cargo` and friends emit: erase the line, return to
        // column 1, print the new state. If any piece is wrong the terminal
        // fills with repeated bars.
        let mut t = Terminal::new(3, 30);
        for pct in [10, 50, 100] {
            t.feed_str(&format!("\x1b[2K\x1b[1GBuilding [{pct}%]"));
        }
        assert_eq!(t.row_text(0), "Building [100%]");
        assert_eq!(t.scrollback_len(), 0, "a redraw is not history");
    }

    #[test]
    fn a_spinner_overwrites_itself() {
        let mut t = Terminal::new(2, 20);
        for frame in ["|", "/", "-", "\\"] {
            t.feed_str(&format!("\r{frame} working"));
        }
        assert_eq!(t.row_text(0), "\\ working");
    }
}

/// Throughput checks for the emulator's hot path.
///
/// Not micro-benchmarks for their own sake: the old reader loop locked a mutex
/// and cloned a `String` **per character**, so a verbose build could saturate a
/// core on terminal bookkeeping alone. These assert the replacement stays in
/// the right order of magnitude, with margins loose enough not to fail on a
/// busy or slow machine.
#[cfg(test)]
mod throughput {
    use super::*;
    use std::time::Instant;

    /// Which build these numbers came from — they differ by ~2x, so a figure
    /// without it is not a figure.
    fn build_kind() -> &'static str {
        if cfg!(debug_assertions) { "debug build" } else { "release build" }
    }

    /// Megabytes per second, given a payload and how long it took.
    fn mbs(bytes: usize, elapsed: std::time::Duration) -> f64 {
        (bytes as f64 / (1024.0 * 1024.0)) / elapsed.as_secs_f64().max(1e-9)
    }

    /// Cost per byte, measured against a baseline taken in the same test on
    /// the same machine at the same moment.
    ///
    /// An absolute MB/s assertion cannot run in the main suite: the same code
    /// measured 14.9 MB/s alone and 4.6 MB/s with a thousand tests competing
    /// for the CPU, so the threshold flipped with machine load rather than
    /// with the code. A ratio against a baseline that suffers the same load is
    /// stable, and it still catches the regression that matters — the old
    /// reader loop allocated and locked per character, which is tens of times
    /// the cost of the parse itself.
    fn ratio_against_baseline(payload: &[u8]) -> f64 {
        // Baseline: touch every byte, doing trivial work.
        let baseline = {
            let start = Instant::now();
            let mut acc = 0u64;
            for _ in 0..3 {
                for &b in payload {
                    acc = acc.wrapping_add(b as u64);
                }
            }
            std::hint::black_box(acc);
            start.elapsed().as_secs_f64() / 3.0
        };

        let measured = {
            let mut t = Terminal::new(40, 120);
            let start = Instant::now();
            for _ in 0..3 {
                t.feed(payload);
            }
            std::hint::black_box(t.cursor());
            start.elapsed().as_secs_f64() / 3.0
        };

        measured / baseline.max(1e-9)
    }

    #[test]
    fn plain_output_costs_a_bounded_multiple_of_touching_the_bytes() {
        let payload: Vec<u8> = "   Compiling some-crate v1.2.3 (/path/to/crate)\r\n"
            .repeat(512)
            .into_bytes();
        let ratio = ratio_against_baseline(&payload);
        println!("  plain: {ratio:.1}x the cost of touching each byte");
        // Roughly 15-30x locally. The ceiling catches a return to per-character
        // allocation, which was hundreds of times the baseline.
        assert!(
            ratio < 150.0,
            "plain output cost {ratio:.1}x baseline; a per-character allocation \
             regression looks like this"
        );
    }

    #[test]
    fn escape_heavy_output_costs_a_bounded_multiple_too() {
        let payload: Vec<u8> = "\x1b[32mok\x1b[0m \x1b[31mfail\x1b[0m \x1b[1;34mnote\x1b[0m\r\n"
            .repeat(512)
            .into_bytes();
        let ratio = ratio_against_baseline(&payload);
        println!("  escape-heavy: {ratio:.1}x baseline");
        // Higher than plain by design: each sequence is a state transition and
        // a style update.
        assert!(ratio < 400.0, "escape-heavy cost {ratio:.1}x baseline");
    }

    #[test]
    fn feeding_twice_the_bytes_takes_about_twice_as_long() {
        // Linearity is the property that matters: a quadratic regression (a
        // buffer rescanned per chunk, say) would show here regardless of load.
        let unit: Vec<u8> = "a line of output\r\n".repeat(2_000).into_bytes();
        let double: Vec<u8> = "a line of output\r\n".repeat(4_000).into_bytes();

        let mut t1 = Terminal::new(40, 120);
        let start = Instant::now();
        t1.feed(&unit);
        let single = start.elapsed().as_secs_f64();

        let mut t2 = Terminal::new(40, 120);
        let start = Instant::now();
        t2.feed(&double);
        let twice = start.elapsed().as_secs_f64();

        println!("  linearity: {:.2}x for 2x the bytes", twice / single.max(1e-9));
        assert!(
            twice < single * 4.0 + 0.01,
            "2x the input took {:.1}x the time; that is not linear",
            twice / single.max(1e-9)
        );
    }

    #[test]
    fn a_redrawn_progress_bar_costs_nothing_per_frame() {
        // The pathological shape for a line-accumulating implementation: the
        // same line rewritten tens of thousands of times. It must not grow
        // scrollback or slow down as it goes.
        let mut t = Terminal::new(30, 100);
        let start = Instant::now();
        for i in 0..20_000u32 {
            t.feed_str(&format!("\r\x1b[2KBuilding [{}%]", i % 100));
        }
        let elapsed = start.elapsed();

        println!(
            "  20k progress redraws: {:?} ({:.1}us each)",
            elapsed,
            elapsed.as_secs_f64() * 1e6 / 20_000.0
        );
        assert_eq!(t.scrollback_len(), 0, "a redraw is not history");
        assert!(
            elapsed.as_millis() < 2_000,
            "20k redraws took {elapsed:?}; a redraw must be O(1)"
        );
    }

    #[test]
    fn scrolling_stays_linear_as_scrollback_fills() {
        // Trimming a line at a time would make this quadratic; the block trim
        // keeps it flat. Compare the first batch of lines against a later one
        // once the cap has been hit.
        let mut t = Terminal::new(24, 80);
        let line = "a line of build output that is reasonably long\r\n";

        let start = Instant::now();
        for _ in 0..2_000 {
            t.feed_str(line);
        }
        let early = start.elapsed();

        // Push well past the scrollback cap so trimming is active.
        for _ in 0..MAX_SCROLLBACK {
            t.feed_str(line);
        }

        let start = Instant::now();
        for _ in 0..2_000 {
            t.feed_str(line);
        }
        let late = start.elapsed();

        assert!(t.scrollback_len() <= MAX_SCROLLBACK);
        // Generous factor: the point is "not quadratic", not a precise ratio.
        assert!(
            late.as_secs_f64() < early.as_secs_f64() * 8.0 + 0.05,
            "scrolling degraded once scrollback filled: {early:?} then {late:?}"
        );
    }

    #[test]
    fn styled_row_extraction_is_cheap_enough_for_a_render_tick() {
        // The renderer calls this every frame, so it has to be far below a
        // 16ms budget for a full screen.
        let mut t = Terminal::new(50, 200);
        for r in 0..50 {
            t.feed_str(&format!("\x1b[{};1H\x1b[36mrow {r} with some colour\x1b[0m", r + 1));
        }
        let start = Instant::now();
        for _ in 0..200 {
            let _ = t.screen_text();
        }
        let per_call = start.elapsed().as_secs_f64() / 200.0;
        println!("  full-screen read:    {:.3} ms (16ms frame budget)", per_call * 1000.0);
        assert!(
            per_call < 0.004,
            "{:.3}ms per screen read is too slow for a 16ms frame",
            per_call * 1000.0
        );
    }
}
