//! Per-document search and replacement. Regex offsets stay in bytes until a
//! match is passed to the editor, whose positions count Unicode scalar values.

use crate::cursor::{Position, Selection};
use regex::{Captures, Match, Regex, RegexBuilder};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FindMatch {
    pub row: usize,
    /// UTF-8 byte offsets into the buffer line.
    pub start_col: usize,
    pub end_col: usize,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FindOptions {
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub is_regex: bool,
}

#[derive(Clone, Debug)]
pub struct FindPattern {
    regex: Regex,
    expand_captures: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct FindEdit {
    pub range: Selection,
    pub text: String,
    pub count: usize,
}

#[derive(Clone, Copy)]
pub enum FindDirection {
    Next { include_current: bool },
    Previous,
}

impl FindPattern {
    pub fn new(query: &str, options: &FindOptions) -> Option<Self> {
        Some(Self {
            regex: FindReplaceEngine::compile_pattern(query, options)?,
            expand_captures: options.is_regex,
        })
    }

    pub fn count(&self, lines: &[String]) -> usize {
        lines
            .iter()
            .enumerate()
            .map(|(row, line)| {
                self.regex
                    .find_iter(line_body(line, row + 1 < lines.len()))
                    .count()
            })
            .sum()
    }

    pub fn locate(
        &self,
        lines: &[String],
        from: Position,
        direction: FindDirection,
    ) -> Option<Selection> {
        let byte = lines
            .get(from.row)
            .map_or(0, |line| byte_at(line, from.col).unwrap_or(line.len()));
        let (row, hit) = self.find_from(lines, from.row, byte, direction)?;
        Some(selection_for_row(lines[row].as_str(), row, hit))
    }

    fn find_from<'a>(
        &self,
        lines: &'a [String],
        row: usize,
        byte: usize,
        direction: FindDirection,
    ) -> Option<(usize, Match<'a>)> {
        let len = lines.len();
        let row = row.min(len);
        let tail = row.saturating_add(1).min(len);
        let subject = |row: usize| line_body(&lines[row], row + 1 < len);
        let current = (row < len).then(|| self.regex.find_iter(subject(row)));
        match direction {
            FindDirection::Next { include_current } => current
                .and_then(|mut hits| {
                    hits.find(|hit| hit.start() > byte || (include_current && hit.start() == byte))
                })
                .map(|hit| (row, hit))
                .or_else(|| {
                    (tail..len)
                        .chain(0..tail)
                        .find_map(|row| self.regex.find(subject(row)).map(|hit| (row, hit)))
                }),
            FindDirection::Previous => current
                .and_then(|hits| hits.take_while(|hit| hit.start() < byte).last())
                .map(|hit| (row, hit))
                .or_else(|| {
                    (0..row).rev().chain((row..len).rev()).find_map(|row| {
                        self.regex
                            .find_iter(subject(row))
                            .last()
                            .map(|hit| (row, hit))
                    })
                }),
        }
    }

    pub fn replacement_at(
        &self,
        lines: &[String],
        range: Selection,
        replacement: &str,
    ) -> Option<FindEdit> {
        let start = range.start();
        let end = range.end();
        if start.row != end.row {
            return None;
        }
        let raw = lines.get(start.row)?;
        let line = line_body(raw, start.row + 1 < lines.len());
        let (start_byte, end_byte) = (byte_at(line, start.col)?, byte_at(line, end.col)?);
        let text = self.replacement_for(line, start_byte, end_byte, replacement)?;
        Some(FindEdit {
            range,
            text,
            count: 1,
        })
    }

    /// Build one edit spanning the changed lines. Applying each match to the
    /// piece table separately would repeatedly shift its line offsets.
    pub fn replacements(&self, lines: &[String], replacement: &str) -> Option<FindEdit> {
        let replacement = self.prepare_replacement(replacement);
        let mut changed = None;
        let mut text = String::new();
        let mut count = 0;
        for (row, raw) in lines.iter().enumerate() {
            let Some((new_line, matches)) =
                self.replace_line(raw, row + 1 < lines.len(), &replacement)
            else {
                continue;
            };
            if new_line == *raw {
                continue;
            }
            let first = if let Some((first, last)) = changed {
                for unchanged in &lines[last + 1..row] {
                    text.push('\n');
                    text.push_str(unchanged);
                }
                text.push('\n');
                first
            } else {
                row
            };
            text.push_str(&new_line);
            count += matches;
            changed = Some((first, row));
        }
        let (first, last) = changed?;
        Some(FindEdit {
            range: Selection::new(
                Position::new(first, 0),
                Position::new(last, lines[last].chars().count()),
            ),
            text,
            count,
        })
    }

    fn replacement_for(
        &self,
        line: &str,
        start: usize,
        end: usize,
        replacement: &str,
    ) -> Option<String> {
        // Expand against the original line so anchors and word boundaries see
        // the same surrounding text they saw during Find.
        if start > end || !line.is_char_boundary(start) || !line.is_char_boundary(end) {
            return None;
        }
        let captures = self.regex.captures_at(line, start)?;
        let hit = captures.get(0)?;
        if hit.start() != start || hit.end() != end {
            return None;
        }
        let prepared = self.prepare_replacement(replacement);
        let mut text = String::new();
        self.append_replacement(&captures, &prepared, &mut text);
        Some(text)
    }

    fn prepare_replacement<'a>(&self, replacement: &'a str) -> std::borrow::Cow<'a, str> {
        if self.expand_captures {
            FindReplaceEngine::normalize_replacement(replacement).into()
        } else {
            replacement.into()
        }
    }

    fn append_replacement(&self, captures: &Captures<'_>, replacement: &str, output: &mut String) {
        if self.expand_captures {
            captures.expand(replacement, output);
        } else {
            output.push_str(replacement);
        }
    }

    fn replace_line(
        &self,
        raw: &str,
        terminated: bool,
        replacement: &str,
    ) -> Option<(String, usize)> {
        let mut after = 0;
        let mut count = 0;
        let mut text = String::new();
        for captures in self.regex.captures_iter(line_body(raw, terminated)) {
            let hit = captures.get(0).expect("capture group zero is the match");
            text.push_str(&raw[after..hit.start()]);
            self.append_replacement(&captures, replacement, &mut text);
            after = hit.end();
            count += 1;
        }
        if count == 0 {
            return None;
        }
        text.push_str(&raw[after..]);
        Some((text, count))
    }
}

fn byte_at(line: &str, column: usize) -> Option<usize> {
    line.char_indices()
        .map(|(offset, _)| offset)
        .chain(std::iter::once(line.len()))
        .nth(column)
}

fn line_body(line: &str, terminated: bool) -> &str {
    if terminated {
        line.strip_suffix('\r').unwrap_or(line)
    } else {
        line
    }
}

fn selection_for_row(line: &str, row: usize, hit: Match<'_>) -> Selection {
    let start = line[..hit.start()].chars().count();
    let end = start + hit.as_str().chars().count();
    Selection::new(Position::new(row, start), Position::new(row, end))
}

fn owned_match(row: usize, hit: Match<'_>) -> FindMatch {
    FindMatch {
        row,
        start_col: hit.start(),
        end_col: hit.end(),
        text: hit.as_str().to_owned(),
    }
}

pub struct FindReplaceEngine;

impl FindReplaceEngine {
    pub fn compile_pattern(query: &str, options: &FindOptions) -> Option<Regex> {
        if query.is_empty() {
            return None;
        }
        let pattern = if options.is_regex {
            query.to_owned()
        } else {
            regex::escape(query)
        };
        let pattern = if options.whole_word {
            format!(r"\b(?:{pattern})\b")
        } else {
            pattern
        };
        RegexBuilder::new(&pattern)
            .case_insensitive(!options.case_sensitive)
            .build()
            .ok()
    }

    pub fn find_all(lines: &[String], query: &str, options: &FindOptions) -> Vec<FindMatch> {
        let Some(pattern) = FindPattern::new(query, options) else {
            return Vec::new();
        };
        lines
            .iter()
            .enumerate()
            .flat_map(|(row, line)| {
                pattern
                    .regex
                    .find_iter(line_body(line, row + 1 < lines.len()))
                    .map(move |hit| owned_match(row, hit))
            })
            .collect()
    }

    pub fn find_next(
        lines: &[String],
        query: &str,
        options: &FindOptions,
        row: usize,
        col: usize,
    ) -> Option<FindMatch> {
        let (row, hit) = FindPattern::new(query, options)?.find_from(
            lines,
            row,
            col,
            FindDirection::Next {
                include_current: false,
            },
        )?;
        Some(owned_match(row, hit))
    }

    pub fn find_prev(
        lines: &[String],
        query: &str,
        options: &FindOptions,
        row: usize,
        col: usize,
    ) -> Option<FindMatch> {
        let (row, hit) = FindPattern::new(query, options)?.find_from(
            lines,
            row,
            col,
            FindDirection::Previous,
        )?;
        Some(owned_match(row, hit))
    }

    pub fn replace_one(
        lines: &mut [String],
        query: &str,
        replacement: &str,
        options: &FindOptions,
        hit: &FindMatch,
    ) -> bool {
        let terminated = hit.row < lines.len().saturating_sub(1);
        let Some(line) = lines.get_mut(hit.row) else {
            return false;
        };
        let Some(text) = FindPattern::new(query, options).and_then(|pattern| {
            pattern.replacement_for(
                line_body(line, terminated),
                hit.start_col,
                hit.end_col,
                replacement,
            )
        }) else {
            return false;
        };
        line.replace_range(hit.start_col..hit.end_col, &text);
        true
    }

    pub fn replace_all(
        lines: &mut [String],
        query: &str,
        replacement: &str,
        options: &FindOptions,
    ) -> usize {
        let Some(pattern) = FindPattern::new(query, options) else {
            return 0;
        };
        let replacement = pattern.prepare_replacement(replacement);
        let len = lines.len();
        lines
            .iter_mut()
            .enumerate()
            .map(|(row, line)| {
                pattern
                    .replace_line(line, row + 1 < len, &replacement)
                    .map_or(0, |(text, count)| {
                        *line = text;
                        count
                    })
            })
            .sum()
    }

    /// Normalize numbered captures so an adjacent letter or underscore is
    /// treated as literal text. Preserve escaped dollar pairs.
    pub fn normalize_replacement(replacement: &str) -> String {
        let mut output = String::with_capacity(replacement.len());
        let mut chars = replacement.chars().peekable();
        while let Some(ch) = chars.next() {
            if ch != '$' {
                output.push(ch);
            } else if chars.next_if_eq(&'$').is_some() {
                output.push_str("$$");
            } else if chars.peek().is_some_and(char::is_ascii_digit) {
                output.push_str("${");
                while let Some(digit) = chars.next_if(char::is_ascii_digit) {
                    output.push(digit);
                }
                output.push('}');
            } else {
                output.push(ch);
            }
        }
        output
    }
}

#[cfg(test)]
mod tests {
    use super::{FindOptions, FindReplaceEngine};

    #[test]
    fn test_find_all_basic_and_case_sensitivity() {
        let lines = vec![
            "Hello world".to_string(),
            "hello rust".to_string(),
            "HELLO GPUI".to_string(),
        ];

        // Case insensitive
        let opt_i = FindOptions {
            case_sensitive: false,
            whole_word: false,
            is_regex: false,
        };
        let m1 = FindReplaceEngine::find_all(&lines, "hello", &opt_i);
        assert_eq!(m1.len(), 3);

        // Case sensitive
        let opt_s = FindOptions {
            case_sensitive: true,
            whole_word: false,
            is_regex: false,
        };
        let m2 = FindReplaceEngine::find_all(&lines, "hello", &opt_s);
        assert_eq!(m2.len(), 1);
        assert_eq!(m2[0].row, 1);
    }

    #[test]
    fn test_find_whole_word() {
        let lines = vec!["cat concatenate cat".to_string()];
        let opt = FindOptions {
            case_sensitive: false,
            whole_word: true,
            is_regex: false,
        };
        let matches = FindReplaceEngine::find_all(&lines, "cat", &opt);
        assert_eq!(matches.len(), 2);
        assert_eq!(matches[0].start_col, 0);
        assert_eq!(matches[1].start_col, 16);
    }

    #[test]
    fn test_regex_with_capture_groups() {
        let mut lines = vec![
            "fn compute_a() {}".to_string(),
            "fn compute_b() {}".to_string(),
        ];
        let opt = FindOptions {
            case_sensitive: true,
            whole_word: false,
            is_regex: true,
        };

        let count = FindReplaceEngine::replace_all(&mut lines, r"fn (\w+)", "pub fn $1_v2", &opt);
        assert_eq!(count, 2);
        assert_eq!(lines[0], "pub fn compute_a_v2() {}");
        assert_eq!(lines[1], "pub fn compute_b_v2() {}");
    }

    #[test]
    fn test_find_next_and_prev_wrapping() {
        let lines = vec!["alpha".to_string(), "beta".to_string(), "alpha".to_string()];
        let opt = FindOptions::default();

        // Next from line 0 -> line 2
        let n1 = FindReplaceEngine::find_next(&lines, "alpha", &opt, 0, 1).unwrap();
        assert_eq!(n1.row, 2);

        // Next from line 2 -> wrap to line 0
        let n2 = FindReplaceEngine::find_next(&lines, "alpha", &opt, 2, 1).unwrap();
        assert_eq!(n2.row, 0);

        // Prev from line 0 -> wrap to line 2
        let p1 = FindReplaceEngine::find_prev(&lines, "alpha", &opt, 0, 0).unwrap();
        assert_eq!(p1.row, 2);
    }
}
