//! `language-configuration.json` (JSONC): comments, brackets, auto-closing pairs.

use crate::Result;
use serde_json::Value;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct LanguageConfig {
    pub line_comment: Option<String>,
    pub block_comment: Option<(String, String)>,
    pub brackets: Vec<(String, String)>,
    pub auto_closing_pairs: Vec<(String, String)>,
    pub surrounding_pairs: Vec<(String, String)>,
}

impl LanguageConfig {
    pub fn parse(text: &str) -> Result<Self> {
        let v: Value = serde_json::from_str(&strip_jsonc(text.trim_start_matches('\u{feff}')))?;
        let comments = v.get("comments");
        let line_comment = comments.and_then(|c| c.get("lineComment")).and_then(|l| match l {
            Value::String(s) => Some(s.clone()),
            Value::Object(o) => o.get("comment").and_then(Value::as_str).map(str::to_string),
            _ => None,
        });
        let block_comment = comments
            .and_then(|c| c.get("blockComment"))
            .and_then(Value::as_array)
            .and_then(|a| Some((a.first()?.as_str()?.to_string(), a.get(1)?.as_str()?.to_string())));
        Ok(Self {
            line_comment,
            block_comment,
            brackets: pairs(v.get("brackets")),
            auto_closing_pairs: pairs(v.get("autoClosingPairs")),
            surrounding_pairs: pairs(v.get("surroundingPairs")),
        })
    }
}

/// Pairs are `["(", ")"]` or `{"open": "(", "close": ")"}`.
fn pairs(v: Option<&Value>) -> Vec<(String, String)> {
    let Some(a) = v.and_then(Value::as_array) else { return vec![] };
    a.iter()
        .filter_map(|p| match p {
            Value::Array(x) => Some((x.first()?.as_str()?.to_string(), x.get(1)?.as_str()?.to_string())),
            Value::Object(o) => Some((o.get("open")?.as_str()?.to_string(), o.get("close")?.as_str()?.to_string())),
            _ => None,
        })
        .collect()
}

/// Remove `//` and `/* */` comments (outside strings) and trailing commas.
pub fn strip_jsonc(src: &str) -> String {
    let b: Vec<char> = src.chars().collect();
    let mut out = String::with_capacity(src.len());
    let (mut i, mut in_str) = (0, false);
    while i < b.len() {
        let c = b[i];
        if in_str {
            out.push(c);
            if c == '\\' && i + 1 < b.len() {
                out.push(b[i + 1]);
                i += 1;
            } else if c == '"' {
                in_str = false;
            }
        } else if c == '"' {
            in_str = true;
            out.push(c);
        } else if c == '/' && b.get(i + 1) == Some(&'/') {
            while i < b.len() && b[i] != '\n' {
                i += 1;
            }
            continue;
        } else if c == '/' && b.get(i + 1) == Some(&'*') {
            i += 2;
            while i + 1 < b.len() && !(b[i] == '*' && b[i + 1] == '/') {
                i += 1;
            }
            i += 2;
            continue;
        } else if c == ',' && next_significant(&b, i + 1).is_some_and(|n| n == '}' || n == ']') {
            // trailing comma
        } else {
            out.push(c);
        }
        i += 1;
    }
    out
}

fn next_significant(b: &[char], mut i: usize) -> Option<char> {
    while i < b.len() {
        if !b[i].is_whitespace() {
            return Some(b[i]);
        }
        i += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_jsonc_with_comments_and_trailing_commas() {
        let t = r#"{
          // line
          "comments": { "lineComment": "//", "blockComment": ["/*", "*/"], },
          "brackets": [["{","}"], ["(", ")"],],
          "autoClosingPairs": [{"open":"\"","close":"\"","notIn":["string"]}, ["[","]"]],
          /* block "//" not a comment */
          "surroundingPairs": [["<",">"]]
        }"#;
        let c = LanguageConfig::parse(t).unwrap();
        assert_eq!(c.line_comment.as_deref(), Some("//"));
        assert_eq!(c.block_comment, Some(("/*".into(), "*/".into())));
        assert_eq!(c.brackets.len(), 2);
        assert_eq!(c.auto_closing_pairs[0], ("\"".into(), "\"".into()));
        assert_eq!(c.surrounding_pairs.len(), 1);
    }

    #[test]
    fn slashes_inside_strings_survive() {
        let c = LanguageConfig::parse(r#"{"comments":{"lineComment":"//"}}"#).unwrap();
        assert_eq!(c.line_comment.as_deref(), Some("//"));
    }
}
