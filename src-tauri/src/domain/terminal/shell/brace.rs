//! Brace expansion — `{a,b}` and `{1..9}`.
//!
//! Not POSIX: `sh` prints `{1..3}` literally, and that is correct. But every
//! script and every agent writes `mkdir -p build/{debug,release}` and
//! `mv f.{c,h}`, because bash and zsh have had this for decades. A shell that
//! prints the braces back does not fail loudly — it silently creates a
//! directory named `{debug,release}`.
//!
//! It runs **before** every other expansion, on the word's literal text only,
//! which is why it lives apart from [`expand`](super::expand): a brace in a
//! variable's *value* does not expand (`x='{a,b}'; echo $x` prints the braces),
//! and neither does a quoted one.

use super::lexer::{Part, Word};

/// Split one word into the words its braces produce.
///
/// Returns the word unchanged when it has no brace group, which is the common
/// case and costs one scan.
pub fn expand(word: &Word) -> Vec<Word> {
    let expandable = |p: &Part| match p {
        Part::Lit { text, quoted } => !quoted && has_group(text),
        _ => false,
    };
    if !word.0.iter().any(expandable) {
        return vec![word.clone()];
    }

    // The cross product across parts: `{a,b}-{1,2}` is four words.
    //
    // ponytail: a group has to sit inside one literal part, so `{a,$x}` stays
    // literal. Spanning parts means expanding before the lexer's parts exist,
    // i.e. a second pass over raw text that re-derives quoting. Every form
    // anyone writes — `{a,b}`, `{1..9}`, `f.{c,h}`, `d/{x,y}/m` — is one part.
    let mut words: Vec<Vec<Part>> = vec![Vec::new()];
    for part in &word.0 {
        match part {
            Part::Lit { text, quoted: false } if has_group(text) => {
                let alternatives = expand_text(text);
                words = words
                    .into_iter()
                    .flat_map(|prefix| {
                        alternatives.iter().map(move |alt| {
                            let mut next = prefix.clone();
                            next.push(Part::Lit {
                                text: alt.clone(),
                                quoted: false,
                            });
                            next
                        })
                    })
                    .collect();
            }
            other => {
                for w in &mut words {
                    w.push(other.clone());
                }
            }
        }
    }
    words.into_iter().map(Word).collect()
}

/// Is there a group worth expanding? `{a}` and `{}` are literal, as in bash.
fn has_group(s: &str) -> bool {
    find_group(s).is_some()
}

/// One literal's text, expanded into every string its braces produce.
fn expand_text(s: &str) -> Vec<String> {
    let Some((pre, body, post)) = find_group(s) else {
        return vec![s.to_string()];
    };
    let mut out = Vec::new();
    for alt in alternatives(body) {
        // The alternative itself can nest: `{a,{b,c}}`.
        for expanded in expand_text(&alt) {
            for tail in expand_text(post) {
                out.push(format!("{pre}{expanded}{tail}"));
            }
        }
    }
    out
}

/// Locate the first group that actually expands, as `(before, body, after)`.
///
/// Scans past a `{` whose body is not a group, so `${a}` left as literal text
/// and a bare `{}` do not swallow the rest of the word.
fn find_group(s: &str) -> Option<(&str, &str, &str)> {
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => {
                i += 2;
                continue;
            }
            b'{' => {
                if let Some(end) = matching_brace(s, i) {
                    let body = &s[i + 1..end];
                    if is_group(body) {
                        return Some((&s[..i], body, &s[end + 1..]));
                    }
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// The index of the `}` closing the `{` at `open`, nesting included.
fn matching_brace(s: &str, open: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut depth = 0usize;
    let mut i = open;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 1,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// A body expands only as a comma list or a sequence. `{a}` is neither.
fn is_group(body: &str) -> bool {
    !split_commas(body).is_empty() || sequence(body).is_some()
}

/// The strings one group's body stands for.
fn alternatives(body: &str) -> Vec<String> {
    let commas = split_commas(body);
    if !commas.is_empty() {
        return commas;
    }
    sequence(body).unwrap_or_else(|| vec![format!("{{{body}}}")])
}

/// Split on the commas at this level, or nothing when there are none —
/// a body without a top-level comma is not a comma list.
fn split_commas(body: &str) -> Vec<String> {
    let bytes = body.as_bytes();
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    let mut i = 0usize;
    let mut found = false;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 1,
            b'{' => depth += 1,
            b'}' => depth = depth.saturating_sub(1),
            b',' if depth == 0 => {
                parts.push(body[start..i].to_string());
                start = i + 1;
                found = true;
            }
            _ => {}
        }
        i += 1;
    }
    if !found {
        return Vec::new();
    }
    parts.push(body[start..].to_string());
    parts
}

/// `{1..9}`, `{9..1}`, `{1..9..2}`, `{a..e}` — `None` when it is not one.
fn sequence(body: &str) -> Option<Vec<String>> {
    let mut fields = body.split("..");
    let from = fields.next()?;
    let to = fields.next()?;
    let step = fields.next();
    if fields.next().is_some() || from.is_empty() || to.is_empty() {
        return None;
    }
    let step: Option<i64> = match step {
        Some(s) => Some(s.parse().ok()?),
        None => None,
    };
    if step == Some(0) {
        return None;
    }

    if let (Ok(a), Ok(b)) = (from.parse::<i64>(), to.parse::<i64>()) {
        // bash pads to the wider endpoint when either was written padded.
        let width = [from, to]
            .iter()
            .filter(|f| {
                let digits = f.strip_prefix('-').unwrap_or(f);
                digits.len() > 1 && digits.starts_with('0')
            })
            .map(|f| f.len())
            .max();
        let stride = step.map(i64::abs).unwrap_or(1);
        let mut out = Vec::new();
        let mut n = a;
        while if a <= b { n <= b } else { n >= b } {
            out.push(match width {
                Some(w) if n < 0 => format!("-{:0>width$}", -n, width = w.saturating_sub(1)),
                Some(w) => format!("{n:0>w$}"),
                None => n.to_string(),
            });
            n += if a <= b { stride } else { -stride };
        }
        return Some(out);
    }

    // A character range: single characters only, so `{a..e}` works and
    // `{ab..e}` is left alone rather than guessed at.
    let (a, b) = (as_single_char(from)?, as_single_char(to)?);
    let stride = step.map(i64::abs).unwrap_or(1) as u32;
    let mut out = Vec::new();
    let mut c = a as u32;
    loop {
        if let Some(ch) = char::from_u32(c) {
            out.push(ch.to_string());
        }
        if a <= b {
            if c + stride > b as u32 {
                break;
            }
            c += stride;
        } else {
            if c < b as u32 + stride {
                break;
            }
            c -= stride;
        }
    }
    Some(out)
}

fn as_single_char(s: &str) -> Option<char> {
    let mut chars = s.chars();
    let c = chars.next()?;
    chars.next().is_none().then_some(c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::terminal::shell::lexer::{lex, Token};

    /// Lex one word and expand its braces, as a command line would.
    fn words(src: &str) -> Vec<String> {
        let word = match lex(src).unwrap().into_iter().next().unwrap() {
            Token::Word(w) => w,
            other => panic!("not a word: {other:?}"),
        };
        expand(&word)
            .iter()
            .map(|w| {
                w.0.iter()
                    .map(|p| match p {
                        Part::Lit { text, .. } => text.clone(),
                        other => format!("{other:?}"),
                    })
                    .collect()
            })
            .collect()
    }

    #[test]
    fn comma_lists_expand_and_keep_their_surroundings() {
        assert_eq!(words("{a,b}"), ["a", "b"]);
        assert_eq!(words("f.{c,h}"), ["f.c", "f.h"]);
        assert_eq!(words("build/{debug,release}/bin"), [
            "build/debug/bin",
            "build/release/bin"
        ]);
        // An empty alternative is a real one: `f{,.bak}` is the rename idiom.
        assert_eq!(words("f{,.bak}"), ["f", "f.bak"]);
    }

    #[test]
    fn groups_multiply_and_nest() {
        assert_eq!(words("{a,b}{1,2}"), ["a1", "a2", "b1", "b2"]);
        assert_eq!(words("{a,{b,c}}"), ["a", "b", "c"]);
    }

    #[test]
    fn sequences_count_both_ways_and_can_step() {
        assert_eq!(words("{1..4}"), ["1", "2", "3", "4"]);
        assert_eq!(words("{4..1}"), ["4", "3", "2", "1"]);
        assert_eq!(words("{1..9..3}"), ["1", "4", "7"]);
        assert_eq!(words("{-1..2}"), ["-1", "0", "1", "2"]);
        // Padding is kept, and to the wider endpoint, as bash does.
        assert_eq!(words("{08..11}"), ["08", "09", "10", "11"]);
        assert_eq!(words("{a..e}"), ["a", "b", "c", "d", "e"]);
        assert_eq!(words("{e..a..2}"), ["e", "c", "a"]);
    }

    #[test]
    fn what_is_not_a_group_is_left_exactly_as_written() {
        // These all matter: a shell that expands them breaks real scripts.
        for literal in [
            "{a}",        // one alternative is not a list
            "{}",         // nothing to expand
            "{1..}",      // half a sequence
            "{ab..e}",    // not single characters
            "{1..9..0}",  // a zero step would not terminate
            "x{y",        // unbalanced
        ] {
            assert_eq!(words(literal), [literal], "{literal}");
        }
    }

    #[test]
    fn quoting_and_escaping_turn_it_off() {
        // A quoted brace is literal text, which is the whole reason this runs
        // on parts rather than on the raw line.
        assert_eq!(words("'{a,b}'"), ["{a,b}"]);
        assert_eq!(words(r#""{a,b}""#), ["{a,b}"]);
        assert_eq!(words(r"\{a,b\}"), [r"{a,b}"]);
    }
}
