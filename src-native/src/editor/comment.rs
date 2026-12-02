//! Language-aware line comment toggling, planned as a `LineEdit`.

use super::engine::cursor::{Position, Selection};
use super::line_edit::{is_crlf, rows_to_text, strip, touched_rows, LineEdit};

/// Built-in table. Outer `None`: unknown language; inner `None`: no comment syntax (JSON).
fn builtin_syntax(language: &str) -> Option<Option<(&'static str, &'static str)>> {
    Some(Some(match language {
        "python" | "toml" | "bash" | "yaml" | "ruby" | "shell" | "makefile" | "dockerfile" => {
            ("#", "")
        }
        "sql" | "lua" | "haskell" => ("--", ""),
        "html" | "xml" | "markdown" => ("<!--", "-->"),
        "css" | "scss" | "less" => ("/*", "*/"),
        "json" => return Some(None),
        "rust" | "c" | "cpp" | "java" | "javascript" | "typescript" | "go" | "swift" | "kotlin"
        | "zig" | "csharp" | "jsonc" | "javascriptreact" | "typescriptreact" | "objective-c"
        | "objective-cpp" | "php" | "dart" => ("//", ""),
        _ => return None,
    }))
}

/// Comment markers for `language`: built-ins first, then an installed Open VSX extension's
/// `language-configuration.json`, then `//`. `None` for JSON.
pub fn comment_syntax(language: &str) -> Option<(String, String)> {
    if let Some(known) = builtin_syntax(language) {
        return known.map(|(a, b)| (a.to_string(), b.to_string()));
    }
    if let Some(cfg) = crate::editor::engine::lsp::ext_servers::language_config(language) {
        if let Some(l) = cfg.line_comment {
            return Some((l, String::new()));
        }
        if let Some((o, c)) = cfg.block_comment {
            return Some((o, c));
        }
    }
    Some(("//".into(), String::new()))
}

fn indent_of(line: &str) -> usize {
    line.chars().take_while(|c| c.is_whitespace()).count()
}

fn is_commented(line: &str, prefix: &str) -> bool {
    line.trim_start().starts_with(prefix)
}

/// Comment the touched rows, or uncomment them when every non-blank row is
/// already commented.
pub fn toggle_comment(lines: &[String], sel: Selection, language: &str) -> Option<LineEdit> {
    let (prefix, suffix) = comment_syntax(language)?;
    let (prefix, suffix) = (prefix.as_str(), suffix.as_str());
    let (a, b) = touched_rows(sel);
    let body: Vec<&str> = lines[a..=b].iter().map(|l| strip(l)).collect();
    let live: Vec<&&str> = body.iter().filter(|l| !l.trim().is_empty()).collect();
    if live.is_empty() {
        return None;
    }
    let uncomment = live.iter().all(|l| is_commented(l, prefix));
    let col = live.iter().map(|l| indent_of(l)).min().unwrap_or(0);
    // Per-row (column where the change happened, signed change in chars).
    let mut shifts = Vec::with_capacity(body.len());
    let mut rows = Vec::with_capacity(body.len());
    for line in &body {
        if line.trim().is_empty() {
            shifts.push((0, 0isize));
            rows.push(line.to_string());
        } else if uncomment {
            let (row, at, removed) = strip_comment(line, prefix, suffix);
            shifts.push((at, -(removed as isize)));
            rows.push(row);
        } else {
            let chars: Vec<char> = line.chars().collect();
            let head: String = chars[..col].iter().collect();
            let tail: String = chars[col..].iter().collect();
            let sfx = if suffix.is_empty() {
                String::new()
            } else {
                format!(" {suffix}")
            };
            rows.push(format!("{head}{prefix} {tail}{sfx}"));
            shifts.push((col, prefix.chars().count() as isize + 1));
        }
    }
    let adjust = |p: Position| {
        if !(a..=b).contains(&p.row) {
            return p;
        }
        let (at, d) = shifts[p.row - a];
        let new = if p.col >= at {
            (p.col as isize + d).max(at as isize)
        } else {
            p.col as isize
        };
        Position::new(p.row, new as usize)
    };
    let text = rows_to_text(&rows, b + 1 == lines.len(), is_crlf(lines));
    Some(LineEdit {
        first: a,
        last: b,
        text,
        sel: Selection::new(adjust(sel.anchor), adjust(sel.active)),
    })
}

/// Remove the comment markers from `line`: (new row, column of the prefix,
/// chars removed before the end of the prefix).
fn strip_comment(line: &str, prefix: &str, suffix: &str) -> (String, usize, usize) {
    let at = indent_of(line);
    let chars: Vec<char> = line.chars().collect();
    let mut rest: String = chars[at + prefix.chars().count()..].iter().collect();
    let mut removed = prefix.chars().count();
    if rest.starts_with(' ') {
        rest.remove(0);
        removed += 1;
    }
    if !suffix.is_empty() {
        let trimmed = rest.trim_end();
        if let Some(inner) = trimmed.strip_suffix(suffix) {
            rest = inner.trim_end().to_string();
        }
    }
    let head: String = chars[..at].iter().collect();
    (format!("{head}{rest}"), at, removed)
}
