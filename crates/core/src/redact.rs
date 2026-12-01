//! Secret redaction for text that is persisted or shown to a model.
//!
//! Dependency-free scanner: provider token prefixes (OpenAI, Anthropic, GitHub,
//! AWS, Slack, Google, GitLab, Hugging Face), JWTs, PEM private-key blocks,
//! `Bearer` credentials and `SECRET_NAME=value` assignments. One pass, so it is
//! cheap enough to run on every tool result and every persisted record.

pub const REDACTED: &str = "[redacted]";

/// A name containing one of these holds a credential.
const SECRET_NAME_PARTS: &[&str] = &[
    "password",
    "passwd",
    "secret",
    "token",
    "api_key",
    "apikey",
    "api-key",
    "credential",
    "private_key",
    "authorization",
    "bearer",
    "cookie",
];

fn is_token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '=' | '+' | '/')
}

/// True when `name` (an env var, JSON key or header) names a credential.
pub fn is_secret_name(name: &str) -> bool {
    let lower = name
        .trim_matches(|c| c == '"' || c == '\'' || c == '-')
        .to_ascii_lowercase();
    SECRET_NAME_PARTS.iter().any(|p| lower.contains(p))
}

/// Shannon entropy in bits per char.
pub fn entropy(s: &str) -> f64 {
    let mut counts = std::collections::HashMap::new();
    let mut n = 0f64;
    for c in s.chars() {
        *counts.entry(c).or_insert(0f64) += 1.0;
        n += 1.0;
    }
    if n == 0.0 {
        return 0.0;
    }
    counts.values().map(|&c| -(c / n) * (c / n).log2()).sum()
}

/// Provider-shaped tokens and JWTs.
fn is_known_token(t: &str) -> bool {
    let len = t.len();
    let prefixed = |p: &str, min: usize| t.starts_with(p) && len >= min;
    if prefixed("sk-", 20)
        || prefixed("github_pat_", 30)
        || prefixed("glpat-", 20)
        || prefixed("xapp-", 15)
        || prefixed("hf_", 30)
        || prefixed("AIza", 35)
    {
        return true;
    }
    if ["ghp_", "gho_", "ghu_", "ghs_", "ghr_"]
        .iter()
        .any(|p| prefixed(p, 36))
    {
        return true;
    }
    if ["xoxb-", "xoxa-", "xoxp-", "xoxr-", "xoxs-"]
        .iter()
        .any(|p| prefixed(p, 15))
    {
        return true;
    }
    if (t.starts_with("AKIA") || t.starts_with("ASIA"))
        && len == 20
        && t.chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
    {
        return true;
    }
    t.starts_with("eyJ") && len >= 30 && t.split('.').count() == 3
}

/// Replace each `-----BEGIN ... PRIVATE KEY-----` block (or a truncated one).
fn strip_pem(text: &str) -> String {
    const BEGIN: &str = "-----BEGIN ";
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(BEGIN) {
        let after = &rest[start..];
        let label_end = after[BEGIN.len()..].find("-----").unwrap_or(0) + BEGIN.len();
        if !after[..label_end].contains("PRIVATE KEY") {
            out.push_str(&rest[..start + BEGIN.len()]);
            rest = &rest[start + BEGIN.len()..];
            continue;
        }
        out.push_str(&rest[..start]);
        out.push_str(REDACTED);
        rest = match after.find("-----END ") {
            Some(e) => after[e + 9..]
                .find("-----")
                .map_or("", |i| &after[e + 9 + i + 5..]),
            None => "",
        };
    }
    out.push_str(rest);
    out
}

fn redact_token(t: &str, after_bearer: bool) -> Option<String> {
    if let Some((k, v)) = t.split_once('=') {
        if is_secret_name(k) && v.len() >= 6 {
            return Some(format!("{k}={REDACTED}"));
        }
    }
    // Any credential after `Bearer`; a random-looking run is covered by the
    // same rule, the entropy check only matters for the looser `token` prefix.
    let strong = after_bearer && t.len() >= 8;
    (is_known_token(t) || strong).then(|| REDACTED.to_string())
}

/// Redact every credential found in `text`.
pub fn redact_text(text: &str) -> String {
    let text = if text.contains("-----BEGIN ") {
        strip_pem(text)
    } else {
        text.to_string()
    };
    let mut out = String::with_capacity(text.len());
    let mut token = String::new();
    let mut prev = String::new();
    let flush = |token: &mut String, prev: &mut String, out: &mut String| {
        if token.is_empty() {
            return;
        }
        let bearer =
            prev == "bearer" || prev == "basic" || (prev == "token" && entropy(token) >= 3.5);
        match redact_token(token, bearer) {
            Some(r) => out.push_str(&r),
            None => out.push_str(token),
        }
        *prev = token.to_ascii_lowercase();
        token.clear();
    };
    for c in text.chars() {
        if is_token_char(c) {
            token.push(c);
            continue;
        }
        flush(&mut token, &mut prev, &mut out);
        out.push(c);
        if !c.is_whitespace() {
            prev.clear();
        }
    }
    flush(&mut token, &mut prev, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_tokens_are_redacted() {
        let secrets = [
            "sk-proj-abcdefghijklmnopqrstuvwx",
            "sk-ant-api03-abcdefghijklmnopqrstuvwx",
            "ghp_abcdefghijklmnopqrstuvwxyz0123456789",
            "github_pat_11ABCDEFG0abcdefghijklmnopqrst",
            "AKIAIOSFODNN7EXAMPLE",
            "xoxb-123456789012-abcdefghij",
            "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.abcdefghijklmnop",
        ];
        for s in secrets {
            let out = redact_text(&format!("key is {s} ok"));
            assert!(!out.contains(s), "{s} leaked: {out}");
            assert!(out.contains("key is") && out.contains("ok"));
        }
    }

    #[test]
    fn private_key_block_bearer_and_assignments() {
        let pem = "a\n-----BEGIN RSA PRIVATE KEY-----\nMIIEabc\n-----END RSA PRIVATE KEY-----\nb";
        let out = redact_text(pem);
        assert!(
            !out.contains("MIIEabc") && out.starts_with("a\n") && out.ends_with("\nb"),
            "{out}"
        );
        let out = redact_text("Authorization: Bearer Zm9vYmFyMTIzNDU2Nzg5MA done");
        assert!(!out.contains("Zm9vYmFy"), "{out}");
        let out = redact_text("OPENAI_API_KEY=abcdef123456 PATH=/usr/bin");
        assert!(
            out.contains("OPENAI_API_KEY=[redacted]") && out.contains("PATH=/usr/bin"),
            "{out}"
        );
    }

    #[test]
    fn ordinary_text_is_untouched() {
        let s = "commit 3f2a9c1d7e8b4a5c6d7e8f9a0b1c2d3e4f5a6b7c fn main() { sk-short }";
        assert_eq!(redact_text(s), s);
    }
}
