//! Emmet abbreviation expansion for HTML (pure std, bounded).
//!
//! Tab stop policy (when `Options::snippet_stops` is true): every empty
//! attribute value and every empty non-void element gets a numbered stop
//! `${1}`, `${2}`, ... in document order, and `$0` is appended at the very end
//! of the expansion. Literal `\`, `$` and `}` in text are escaped.
//! With `snippet_stops == false` the output is plain text without any stops.

mod expand;
mod lex;
mod parse;
mod render;
mod snippets;

/// Expansion options.
#[derive(Clone, Debug)]
pub struct Options {
    /// Indentation unit, e.g. two spaces.
    pub indent: String,
    /// `<br />` instead of `<br>`.
    pub self_closing: bool,
    /// Emit LSP snippet tab stops.
    pub snippet_stops: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options { indent: "  ".to_string(), self_closing: false, snippet_stops: true }
    }
}

/// Expand an Emmet abbreviation into HTML.
pub fn expand_html(abbr: &str, opts: &Options) -> Result<String, String> {
    let abbr = abbr.trim();
    if abbr.is_empty() {
        return Err("empty abbreviation".to_string());
    }
    let items = parse::parse(abbr)?;
    let nodes = expand::expand(&items)?;
    Ok(render::render(&nodes, opts))
}

fn inside_open_tag(prefix: &str) -> bool {
    prefix.rfind('<').is_some_and(|lt| !prefix[lt..].contains('>'))
}

/// Find the trailing abbreviation of `line_before_cursor`; returns the byte
/// start offset and the abbreviation text.
pub fn extract_abbreviation(line: &str) -> Option<(usize, &str)> {
    if inside_open_tag(line) {
        return None;
    }
    let mut start = line.len();
    let (mut sq, mut cu, mut pa) = (0usize, 0usize, 0usize);
    for (i, c) in line.char_indices().rev() {
        let inside = sq > 0 || cu > 0 || pa > 0;
        match c {
            ']' => sq += 1,
            '}' => cu += 1,
            ')' => pa += 1,
            '[' if sq > 0 => sq -= 1,
            '{' if cu > 0 => cu -= 1,
            '(' if pa > 0 => pa -= 1,
            '[' | '{' | '(' if !inside => break,
            _ if inside => {}
            '>' if inside_open_tag(&line[..i]) => break,
            c if c.is_alphanumeric() || "_-:#.$@*+^>!".contains(c) => {}
            _ => break,
        }
        start = i;
    }
    if sq > 0 || cu > 0 || pa > 0 {
        return None;
    }
    let trimmed = line[start..].trim_start_matches(['>', '+', '^', '*']);
    let start = line.len() - trimmed.len();
    let first = trimmed.chars().next()?;
    if !(first.is_alphabetic() || ".#[{(!_".contains(first)) {
        return None;
    }
    Some((start, trimmed))
}
