//! Credential redaction for anything persisted as evidence or shown in a queue.

use serde_json::{json, Value};

const REDACTED: &str = "[redacted]";
const SECRET_HEADERS: &[&str] = &[
    "authorization",
    "cookie",
    "set-cookie",
    "proxy-authorization",
    "x-api-key",
];
/// A JSON key containing one of these holds a credential.
const SECRET_KEY_PARTS: &[&str] = &[
    "password",
    "passwd",
    "secret",
    "token",
    "api_key",
    "apikey",
    "api-key",
    "credential",
    "session",
];

fn is_secret_header(name: &str) -> bool {
    SECRET_HEADERS
        .iter()
        .any(|h| name.trim().eq_ignore_ascii_case(h))
}

fn is_secret_key(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    is_secret_header(name) || SECRET_KEY_PARTS.iter().any(|p| lower.contains(p))
}

/// `Bearer abc`, `Basic abc`, `password=abc` inside free text.
fn scrub_text(text: &str) -> String {
    let mut out = Vec::new();
    let mut words = text.split(' ').peekable();
    while let Some(word) = words.next() {
        let lower = word.to_ascii_lowercase();
        if matches!(lower.as_str(), "bearer" | "basic") && words.peek().is_some() {
            out.push(word.to_string());
            words.next();
            out.push(REDACTED.to_string());
            continue;
        }
        match word.split_once('=') {
            Some((k, _)) if is_secret_key(k.trim_start_matches('-')) => {
                out.push(format!("{k}={REDACTED}"));
            }
            _ => out.push(word.to_string()),
        }
    }
    out.join(" ")
}

/// Strips credentials from arguments: headers objects, secret-named keys,
/// `-H "Name: value"` argv and `Bearer`/`password=` fragments.
pub fn redact(args: &Value) -> Value {
    match args {
        Value::Object(map) => map
            .iter()
            .map(|(k, v)| match is_secret_key(k) && !v.is_object() {
                true => (k.clone(), json!(REDACTED)),
                false => (k.clone(), redact(v)),
            })
            .collect::<serde_json::Map<_, _>>()
            .into(),
        Value::Array(items) => items.iter().map(redact).collect(),
        Value::String(s) => {
            let line = s.strip_prefix("-H=").unwrap_or(s);
            match line.split_once(':') {
                Some((name, _)) if is_secret_header(name) => json!(format!("{name}: {REDACTED}")),
                _ => json!(core_kit::redact::redact_text(&scrub_text(s))),
            }
        }
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_keys_and_inline_credentials_are_redacted() {
        let out = redact(&json!({
            "password": "hunter2",
            "nested": { "api_key": "k", "note": "Bearer abc.def here", "ok": "plain" },
            "argv": ["--user", "x", "password=hunter2", "Cookie: a=b"],
        }))
        .to_string();
        for leaked in ["hunter2", "abc.def", "a=b", "\"k\""] {
            assert!(!out.contains(leaked), "{leaked} leaked in {out}");
        }
        assert!(out.contains("plain") && out.contains("--user"));
    }
}
