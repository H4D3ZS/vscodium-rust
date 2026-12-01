//! Lexical (not semantic) scanning of JavaScript text: module specifiers and
//! API call sites. No parsing and no evaluation; results are leads, not proof.

/// Every offset where `needle` occurs.
pub fn find_all(text: &str, needle: &str, max: usize) -> Vec<usize> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(i) = text[from..].find(needle) {
        out.push(from + i);
        from += i + needle.len();
        if out.len() >= max {
            break;
        }
    }
    out
}

/// The first string literal at or after `pos` within a short window
/// (e.g. the channel in `ipcMain.handle("chan", ...)`).
pub fn string_arg(text: &str, pos: usize) -> Option<String> {
    let window = text.get(pos..(pos + 80).min(text.len()).max(pos))?;
    let q = window.find(['"', '\'', '`'])?;
    let quote = window.as_bytes()[q] as char;
    let rest = &window[q + 1..];
    let end = rest.find(quote)?;
    let s = &rest[..end];
    (!s.is_empty() && s.len() <= 120 && !s.contains('\n')).then(|| s.to_string())
}

/// Module specifiers loaded by `require("x")`, `import("x")`, `from "x"` and
/// bare `import "x"`, with the offset of each occurrence.
pub fn specifiers(text: &str, max: usize) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    for pat in ["require(", "import(", " from ", "import "] {
        for pos in find_all(text, pat, max) {
            let after = pos + pat.len();
            let direct = text[after..].trim_start().starts_with(['"', '\'', '`']);
            if !direct {
                continue;
            }
            if let Some(s) = string_arg(text, after) {
                out.push((pos, s));
            }
        }
    }
    out.sort();
    out.dedup_by(|a, b| a.1 == b.1);
    out.truncate(max);
    out
}

/// The line containing `pos`, trimmed and capped, for use as an evidence snippet.
pub fn line_at(text: &str, pos: usize) -> String {
    let start = text[..pos.min(text.len())].rfind('\n').map_or(0, |i| i + 1);
    let end = text[start..].find('\n').map_or(text.len(), |i| start + i);
    core_kit::clip(text[start..end].trim(), 120).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_specifiers_and_channels() {
        let js = "const fs = require('fs');\nimport x from \"./a\";\nipcMain.handle('do:thing', () => 1)";
        let s = specifiers(js, 50);
        assert!(s.iter().any(|(_, n)| n == "fs") && s.iter().any(|(_, n)| n == "./a"));
        let p = js.find("ipcMain.handle(").unwrap() + "ipcMain.handle(".len();
        assert_eq!(string_arg(js, p).as_deref(), Some("do:thing"));
    }
}
