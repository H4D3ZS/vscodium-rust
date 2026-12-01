//! How a section leaves the knowledge base: hidden characters made visible,
//! an attribution line, and the untrusted-data fence around all upstream text.

use super::Hit;
use crate::domain::ai::provenance::wrap_untrusted;
use core_kit::clip;

const MAX_PATH_BYTES: usize = 200;
const COMMIT_CHARS: usize = 12;
/// Lines kept above the first matching line of an excerpt.
const LEAD_LINES: usize = 2;

/// Zero-width, bidi, tag and control characters can hide instructions from the
/// person reading the same text as the model. They are shown as `\u{XXXX}`
/// rather than dropped, so a bypass payload that relies on one stays accurate.
fn hidden(c: char) -> bool {
    (c.is_control() && !matches!(c, '\n' | '\t' | '\r'))
        || matches!(c as u32,
            0x00AD | 0x061C | 0x180E | 0x200B..=0x200F | 0x2028..=0x202E
            | 0x2060..=0x2064 | 0x2066..=0x206F | 0xFE00..=0xFE0F | 0xFEFF
            | 0xE0000..=0xE007F | 0xE0100..=0xE01EF)
}

pub fn visible(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if hidden(c) {
            out.extend(c.escape_unicode());
        } else {
            out.push(c);
        }
    }
    out
}

/// `repo | path#Lline | commit | licence`. Repo, commit and licence come from
/// the embedded lock; only the path comes from upstream, flattened to one line.
pub fn attribution(hit: &Hit) -> String {
    let path: String = visible(&hit.path)
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .collect();
    format!(
        "{} | {}#L{} | commit {} | {}",
        hit.source.repo,
        clip(&path, MAX_PATH_BYTES),
        hit.line,
        clip(&hit.source.commit, COMMIT_CHARS),
        hit.source.license
    )
}

/// Wrap upstream text (heading included) as untrusted data.
pub fn fenced(hit: &Hit, text: &str) -> String {
    wrap_untrusted(
        &format!("[{}]\n{text}", visible(&hit.heading)),
        &format!("the local bounty knowledge base ({})", hit.source.name),
    )
}

/// At most `max` bytes of `body`, starting just above the first line that
/// mentions a search term.
pub fn excerpt(body: &str, terms: &[String], max: usize) -> String {
    let body = visible(body);
    if body.len() <= max {
        return body;
    }
    let lines: Vec<&str> = body.lines().collect();
    let first = lines
        .iter()
        .position(|l| {
            let l = l.to_lowercase();
            terms.iter().any(|t| l.contains(t.as_str()))
        })
        .unwrap_or(0);
    let mut from = first.saturating_sub(LEAD_LINES);
    // Long lead lines must not push the match out of the window.
    let lead_bytes: usize = lines[from..first].iter().map(|l| l.len() + 1).sum();
    if lead_bytes + lines[first].len().min(max / 2) > max {
        from = first;
    }
    let window = lines[from..].join("\n");
    let lead = if from > 0 { "…\n" } else { "" };
    let tail = if window.len() > max { "\n…" } else { "" };
    format!("{lead}{}{tail}", clip(&window, max))
}

/// One page of a section starting at byte `offset`, cut at a line break when
/// one is near the end. Returns the text and the next offset, if any.
pub fn page(body: &str, offset: usize, max: usize) -> (String, Option<usize>) {
    let body = visible(body);
    let start = clip(&body, offset).len();
    let rest = &body[start..];
    let mut piece = clip(rest, max);
    if piece.len() < rest.len() {
        if let Some(cut) = piece.rfind('\n').filter(|cut| *cut > max / 2) {
            piece = &piece[..=cut];
        }
    }
    let next = start + piece.len();
    (piece.to_string(), (next < body.len()).then_some(next))
}
