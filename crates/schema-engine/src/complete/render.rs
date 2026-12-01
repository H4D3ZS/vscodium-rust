//! Turning schema values into text to insert, for JSON and YAML.

use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Syntax {
    Json,
    Yaml,
}

/// Escape characters that are special inside an LSP snippet.
pub fn escape_snippet(s: &str) -> String {
    s.replace('\\', "\\\\").replace('$', "\\$").replace('}', "\\}")
}

/// One-line value text; snippet-escaped when `snippet`.
pub fn value_text(v: &Value, syntax: Syntax, snippet: bool) -> String {
    let t = match syntax {
        Syntax::Json => v.to_string(),
        Syntax::Yaml => match v {
            Value::Object(m) if m.is_empty() => "{}".into(),
            Value::Array(a) if a.is_empty() => "[]".into(),
            Value::Object(_) | Value::Array(_) => v.to_string(),
            other => yaml_scalar(other),
        },
    };
    if snippet {
        escape_snippet(&t)
    } else {
        t
    }
}

pub fn yaml_scalar(v: &Value) -> String {
    match v {
        Value::String(s) => yaml_string(s),
        Value::Null => "null".into(),
        other => other.to_string(),
    }
}

fn yaml_string(s: &str) -> String {
    let plain = !s.is_empty()
        && !s.starts_with(|c: char| " -?:,[]{}#&*!|>'\"%@`".contains(c))
        && !s.contains(": ")
        && !s.contains(" #")
        && !s.ends_with([' ', ':'])
        && !matches!(s.to_ascii_lowercase().as_str(), "true" | "false" | "null" | "~" | "yes" | "no" | "on" | "off")
        && s.parse::<f64>().is_err();
    if plain {
        s.to_string()
    } else {
        Value::String(s.to_string()).to_string()
    }
}

/// Multi-line rendering of a `defaultSnippets` body. Strings starting with `^`
/// are emitted raw (without quotes, minus the caret) so snippet placeholders work.
pub fn body_text(v: &Value, syntax: Syntax, indent: &str) -> String {
    let mut out = String::new();
    match syntax {
        Syntax::Json => json_pretty(v, indent, &mut out),
        Syntax::Yaml => yaml_block(v, indent, &mut out),
    }
    out
}

fn json_pretty(v: &Value, ind: &str, out: &mut String) {
    let inner = format!("{ind}  ");
    match v {
        Value::String(s) => match s.strip_prefix('^') {
            Some(raw) => out.push_str(raw),
            None => out.push_str(&Value::String(s.clone()).to_string()),
        },
        Value::Array(a) if !a.is_empty() => {
            out.push_str("[\n");
            for (i, x) in a.iter().enumerate() {
                out.push_str(&inner);
                json_pretty(x, &inner, out);
                out.push_str(if i + 1 < a.len() { ",\n" } else { "\n" });
            }
            out.push_str(ind);
            out.push(']');
        }
        Value::Object(m) if !m.is_empty() => {
            out.push_str("{\n");
            for (i, (k, x)) in m.iter().enumerate() {
                out.push_str(&format!("{inner}{}: ", Value::String(k.clone())));
                json_pretty(x, &inner, out);
                out.push_str(if i + 1 < m.len() { ",\n" } else { "\n" });
            }
            out.push_str(ind);
            out.push('}');
        }
        other => out.push_str(&other.to_string()),
    }
}

fn is_container(v: &Value) -> bool {
    matches!(v, Value::Object(m) if !m.is_empty()) || matches!(v, Value::Array(a) if !a.is_empty())
}

fn yaml_leaf(v: &Value) -> String {
    match v {
        Value::String(s) => s.strip_prefix('^').map_or_else(|| yaml_string(s), String::from),
        other => value_text(other, Syntax::Yaml, false),
    }
}

fn yaml_block(v: &Value, ind: &str, out: &mut String) {
    let inner = format!("{ind}  ");
    match v {
        Value::Object(m) if !m.is_empty() => {
            for (i, (k, x)) in m.iter().enumerate() {
                if i > 0 {
                    out.push_str(ind);
                }
                out.push_str(k);
                out.push(':');
                if is_container(x) {
                    out.push('\n');
                    out.push_str(&inner);
                    yaml_block(x, &inner, out);
                } else {
                    out.push(' ');
                    out.push_str(&yaml_leaf(x));
                    out.push('\n');
                }
            }
        }
        Value::Array(a) if !a.is_empty() => {
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push_str(ind);
                }
                out.push_str("- ");
                if is_container(x) {
                    yaml_block(x, &inner, out);
                } else {
                    out.push_str(&yaml_leaf(x));
                    out.push('\n');
                }
            }
        }
        other => out.push_str(&yaml_leaf(other)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn raw_strings_keep_placeholders() {
        let t = body_text(&json!({"name": "^\"${1:foo}\"", "n": 1}), Syntax::Json, "");
        assert!(t.contains("\"name\": \"${1:foo}\""), "{t}");
    }

    #[test]
    fn yaml_snippet_body() {
        let t = body_text(&json!({"a": {"b": 1}, "c": [1, 2]}), Syntax::Yaml, "");
        assert_eq!(t, "a:\n  b: 1\nc:\n  - 1\n  - 2\n");
    }
}
