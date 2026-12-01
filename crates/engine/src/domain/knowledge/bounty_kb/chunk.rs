//! Markdown to searchable sections: one chunk per heading section, long
//! sections split on line boundaries so no chunk exceeds [`MAX_CHUNK_BYTES`].

use core_kit::clip;

pub const MAX_CHUNK_BYTES: usize = 4 * 1024;
const MAX_HEADING_BYTES: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    /// Heading breadcrumb, e.g. `SQL Injection > MSSQL > Error based`.
    pub heading: String,
    /// 1-based line of the section heading, or of the first line of a continuation.
    pub line: usize,
    pub body: String,
}

#[derive(Default)]
struct Builder {
    chunks: Vec<Chunk>,
    /// Open headings as `(level, title)`.
    headings: Vec<(usize, String)>,
    body: String,
    start: Option<usize>,
}

impl Builder {
    fn flush(&mut self) {
        let start = self.start.take();
        if !self.body.trim().is_empty() {
            let titles: Vec<&str> = self.headings.iter().map(|(_, t)| t.as_str()).collect();
            self.chunks.push(Chunk {
                heading: clip(&titles.join(" > "), MAX_HEADING_BYTES).to_string(),
                line: start.unwrap_or(1),
                body: self.body.trim_end().to_string(),
            });
        }
        self.body.clear();
    }

    fn open_heading(&mut self, level: usize, title: &str, line: usize) {
        self.flush();
        self.headings.retain(|(l, _)| *l < level);
        self.headings
            .push((level, clip(title, MAX_HEADING_BYTES).to_string()));
        self.start = Some(line);
    }

    fn push_line(&mut self, mut text: &str, line: usize) {
        loop {
            if !self.body.is_empty() && self.body.len() + text.len() + 1 > MAX_CHUNK_BYTES {
                self.flush();
            }
            if self.body.is_empty() {
                if text.trim().is_empty() {
                    return;
                }
                self.start.get_or_insert(line);
            }
            // A single oversized line (minified payload) is cut into pieces.
            let piece = clip(text, MAX_CHUNK_BYTES - 1);
            self.body.push_str(piece);
            self.body.push('\n');
            text = &text[piece.len()..];
            if text.is_empty() {
                return;
            }
        }
    }
}

/// `(level, title)` for an ATX heading line.
fn heading(line: &str) -> Option<(usize, &str)> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    let rest = &line[indent..];
    let level = rest.len() - rest.trim_start_matches('#').len();
    let title = &rest[level..];
    if indent > 3 || !(1..=6).contains(&level) || !(title.is_empty() || title.starts_with(' ')) {
        return None;
    }
    Some((level, title.trim().trim_end_matches('#').trim_end()))
}

/// `(fence char, run length, rest of line)` when the line starts a code fence run.
fn fence_run(line: &str) -> Option<(char, usize, &str)> {
    let rest = line.trim_start();
    let c = rest.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let run = rest.len() - rest.trim_start_matches(c).len();
    (run >= 3).then(|| (c, run, &rest[run..]))
}

/// Next fence state: `#` lines inside a code block are not headings.
fn next_fence(open: Option<(char, usize)>, line: &str) -> Option<(char, usize)> {
    match (open, fence_run(line)) {
        (None, Some((c, run, info))) if c == '~' || !info.contains('`') => Some((c, run)),
        (Some((oc, on)), Some((c, run, tail)))
            if c == oc && run >= on && tail.trim().is_empty() =>
        {
            None
        }
        _ => open,
    }
}

pub fn chunk_markdown(text: &str) -> Vec<Chunk> {
    let mut builder = Builder::default();
    let mut fence = None;
    for (index, line) in text.lines().enumerate() {
        let found = if fence.is_none() { heading(line) } else { None };
        match found {
            Some((level, title)) => builder.open_heading(level, title, index + 1),
            None => {
                fence = next_fence(fence, line);
                builder.push_line(line, index + 1);
            }
        }
    }
    builder.flush();
    builder.chunks
}
