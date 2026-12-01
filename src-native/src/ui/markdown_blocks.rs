//! Parsing for the chat markdown renderer, kept apart from element building so
//! the result can be cached per message instead of recomputed every frame.

use crate::editor::engine::tokenizer::{TokenType, Tokenizer};
use gpui_kit::gpui::SharedString;
use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, VecDeque};
use std::hash::{Hash, Hasher};
use std::rc::Rc;

/// A run of inline text with one style.
#[derive(Debug, PartialEq)]
pub enum Inline {
    Text(SharedString),
    Code(SharedString),
    Bold(SharedString),
    Italic(SharedString),
    Link { label: SharedString, url: SharedString },
}

#[derive(Debug, PartialEq)]
pub struct CodeBlock {
    pub lang: SharedString,
    /// The whole block, for the copy button.
    pub source: SharedString,
    pub lines: Vec<Vec<(TokenType, SharedString)>>,
}

#[derive(Debug, PartialEq)]
pub enum Block {
    Rule,
    Blank,
    Heading(usize, SharedString),
    Quote(SharedString),
    ListItem { number: Option<usize>, spans: Vec<Inline> },
    Paragraph(Vec<Inline>),
    Code(CodeBlock),
}

pub fn parse(text: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    // `Some` while inside a fence: its language and lines so far.
    let mut fence: Option<(&str, Vec<&str>)> = None;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            fence = match fence {
                Some((lang, lines)) => {
                    blocks.push(Block::Code(code_block(lang, &lines)));
                    None
                }
                None => Some((trimmed.trim_start_matches('`'), Vec::new())),
            };
        } else if let Some((_, lines)) = fence.as_mut() {
            lines.push(line);
        } else {
            blocks.push(parse_line(line, trimmed));
        }
    }
    // Flush any unclosed code block
    if let Some((lang, lines)) = fence {
        if !lines.is_empty() {
            blocks.push(Block::Code(code_block(lang, &lines)));
        }
    }
    blocks
}

fn parse_line(line: &str, trimmed: &str) -> Block {
    if trimmed == "---" || trimmed == "***" || trimmed == "___" {
        return Block::Rule;
    }
    if let Some((level, text)) = parse_heading(trimmed) {
        return Block::Heading(level, text.to_string().into());
    }
    if let Some(quote) = trimmed.strip_prefix("> ") {
        return Block::Quote(quote.to_string().into());
    }
    let bullet = ["- ", "* ", "• "]
        .iter()
        .find_map(|marker| trimmed.strip_prefix(marker));
    if let Some(item) = bullet {
        return Block::ListItem { number: None, spans: parse_inline(item) };
    }
    if let Some((number, item)) = parse_numbered_list(trimmed) {
        return Block::ListItem { number: Some(number), spans: parse_inline(item) };
    }
    if trimmed.is_empty() {
        return Block::Blank;
    }
    Block::Paragraph(parse_inline(line))
}

/// Parse heading level and text: "## Foo" → Some((2, "Foo"))
fn parse_heading(line: &str) -> Option<(usize, &str)> {
    let level = line.chars().take_while(|c| *c == '#').count();
    if (1..=6).contains(&level) {
        let text = line[level..].trim();
        if !text.is_empty() {
            return Some((level, text));
        }
    }
    None
}

/// Parse numbered list: "1. Foo" → Some((1, "Foo"))
fn parse_numbered_list(line: &str) -> Option<(usize, &str)> {
    let dot_pos = line.find(". ")?;
    let num_str = &line[..dot_pos];
    let num: usize = num_str.parse().ok()?;
    Some((num, &line[dot_pos + 2..]))
}

fn code_block(lang: &str, lines: &[&str]) -> CodeBlock {
    let normalized = match lang.to_lowercase().as_str() {
        "rs" | "rust" => "rust",
        "ts" | "typescript" => "typescript",
        "js" | "javascript" => "javascript",
        "py" | "python" => "python",
        "json" => "json",
        "toml" => "toml",
        "sh" | "bash" | "powershell" | "pwsh" => "bash",
        _ => "plaintext",
    };
    CodeBlock {
        lang: lang.to_string().into(),
        source: lines.join("\n").into(),
        lines: lines
            .iter()
            .map(|line| {
                Tokenizer::tokenize_line(line, normalized)
                    .into_iter()
                    .map(|span| (span.token_type, span.text.into()))
                    .collect()
            })
            .collect(),
    }
}

type Chars<'a> = std::iter::Peekable<std::str::Chars<'a>>;

/// Consume up to and including `end`; the flag says whether it was found.
fn take_until(chars: &mut Chars, end: char) -> (String, bool) {
    let mut taken = String::new();
    for next in chars.by_ref() {
        if next == end {
            return (taken, true);
        }
        taken.push(next);
    }
    (taken, false)
}

/// Parse **bold**, *italic*, `code`, and [link](url) formatting.
fn parse_inline(text: &str) -> Vec<Inline> {
    let mut spans = Vec::new();
    let mut chars = text.chars().peekable();
    let mut buf = String::new();
    while let Some(ch) = chars.next() {
        let styled = match ch {
            '`' => Inline::Code(take_until(&mut chars, '`').0.into()),
            '*' if chars.peek() == Some(&'*') => {
                chars.next(); // consume second *
                Inline::Bold(take_bold(&mut chars).into())
            }
            '*' => Inline::Italic(take_until(&mut chars, '*').0.into()),
            '[' => match take_link(&mut chars, &mut buf) {
                Some(link) => link,
                None => continue,
            },
            _ => {
                buf.push(ch);
                continue;
            }
        };
        // A link has already flushed; flushing an empty buffer is a no-op.
        flush_text(&mut buf, &mut spans);
        spans.push(styled);
    }
    flush_text(&mut buf, &mut spans);
    spans
}

fn flush_text(buf: &mut String, spans: &mut Vec<Inline>) {
    if !buf.is_empty() {
        spans.push(Inline::Text(std::mem::take(buf).into()));
    }
}

fn take_bold(chars: &mut Chars) -> String {
    let mut bold = String::new();
    while let Some(next) = chars.next() {
        if next == '*' && chars.peek() == Some(&'*') {
            chars.next();
            break;
        }
        bold.push(next);
    }
    bold
}

/// After a `[`: a link, or `None` with the consumed text left in `buf`.
fn take_link(chars: &mut Chars, buf: &mut String) -> Option<Inline> {
    let (label, closed) = take_until(chars, ']');
    if closed && chars.peek() == Some(&'(') {
        chars.next(); // consume (
        let url = take_until(chars, ')').0.trim().to_string();
        return Some(Inline::Link { label: label.into(), url: url.into() });
    }
    buf.push('[');
    buf.push_str(&label);
    if closed {
        buf.push(']');
    }
    None
}

const CACHE_MAX_ENTRIES: usize = 256;
const CACHE_MAX_SOURCE_BYTES: usize = 8 * 1024 * 1024;

/// Parsed blocks keyed by a hash and length of their source, evicted oldest
/// first. Bounded by entry count and by the source bytes represented.
#[derive(Default)]
struct ParseCache {
    entries: HashMap<(u64, usize), Rc<[Block]>>,
    order: VecDeque<(u64, usize)>,
    source_bytes: usize,
}

impl ParseCache {
    fn get_or_parse(&mut self, text: &str) -> Rc<[Block]> {
        let mut hasher = DefaultHasher::new();
        text.hash(&mut hasher);
        let key = (hasher.finish(), text.len());
        if let Some(blocks) = self.entries.get(&key) {
            return blocks.clone();
        }
        let blocks: Rc<[Block]> = parse(text).into();
        self.entries.insert(key, blocks.clone());
        self.order.push_back(key);
        self.source_bytes += text.len();
        while self.order.len() > CACHE_MAX_ENTRIES
            || (self.source_bytes > CACHE_MAX_SOURCE_BYTES && self.order.len() > 1)
        {
            if let Some(old) = self.order.pop_front() {
                self.entries.remove(&old);
                self.source_bytes -= old.1;
            }
        }
        blocks
    }
}

thread_local! {
    /// Only the UI thread renders, so no lock is needed.
    static CACHE: RefCell<ParseCache> = RefCell::new(ParseCache::default());
}

/// `parse`, memoized. For finished messages, not for text still streaming.
pub fn parse_cached(text: &str) -> Rc<[Block]> {
    CACHE.with(|cache| cache.borrow_mut().get_or_parse(text))
}

/// The last `max` bytes or so of a streaming buffer, starting on a line where
/// possible. If the cut lands inside a code fence, the fence is reopened.
pub fn stream_tail(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_string();
    }
    let mut start = text.len() - max;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    if let Some(newline) = text[start..].find('\n') {
        start += newline + 1;
    }
    let (dropped, kept) = text.split_at(start);
    let fences = dropped
        .lines()
        .filter(|line| line.trim_start().starts_with("```"))
        .count();
    let reopen = if fences % 2 == 1 { "```\n" } else { "" };
    format!("{reopen}{kept}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(s: &str) -> Inline {
        Inline::Text(s.to_string().into())
    }

    #[test]
    fn parses_blocks_and_inline_styles() {
        let blocks = parse("# Title\n\n- a `b` **c** *d*\n2. [e]( http://x ) [f] g\n---\n> q");
        assert_eq!(blocks[0], Block::Heading(1, "Title".into()));
        assert_eq!(blocks[1], Block::Blank);
        let bullet = vec![
            text("a "),
            Inline::Code("b".into()),
            text(" "),
            Inline::Bold("c".into()),
            text(" "),
            Inline::Italic("d".into()),
        ];
        assert_eq!(blocks[2], Block::ListItem { number: None, spans: bullet });
        let link = Inline::Link { label: "e".into(), url: "http://x".into() };
        let numbered = vec![link, text(" [f] g")];
        assert_eq!(blocks[3], Block::ListItem { number: Some(2), spans: numbered });
        assert_eq!(blocks[4], Block::Rule);
        assert_eq!(blocks[5], Block::Quote("q".into()));
    }

    #[test]
    fn fenced_code_keeps_source_even_when_unclosed() {
        let blocks = parse("```rust\nfn a() {}\n\n```\n```\nopen");
        let sources: Vec<&str> = blocks
            .iter()
            .filter_map(|b| match b {
                Block::Code(code) => Some(code.source.as_ref()),
                _ => None,
            })
            .collect();
        assert_eq!(sources, ["fn a() {}\n", "open"]);
    }

    #[test]
    fn cache_reuses_parses_and_stays_bounded() {
        let mut cache = ParseCache::default();
        let first = cache.get_or_parse("hello");
        assert!(Rc::ptr_eq(&first, &cache.get_or_parse("hello")));
        for i in 0..CACHE_MAX_ENTRIES * 2 {
            cache.get_or_parse(&format!("message {i}"));
        }
        assert_eq!(cache.entries.len(), CACHE_MAX_ENTRIES);
        assert_eq!(cache.order.len(), CACHE_MAX_ENTRIES);
        assert_eq!(cache.source_bytes, cache.order.iter().map(|k| k.1).sum::<usize>());
    }

    #[test]
    fn stream_tail_is_char_safe_and_reopens_fences() {
        assert_eq!(stream_tail("short", 100), "short");
        let multibyte = "é".repeat(100);
        assert!(stream_tail(&multibyte, 11).len() <= 11);
        assert_eq!(stream_tail("intro\n```\naaaa\nbbbb\ncccc", 10), "```\nbbbb\ncccc");
        assert_eq!(stream_tail("```\nx\n```\nplain\nlast", 9), "last");
    }
}
