//! The single redaction pass for tool results and persisted records.
//!
//! Strings go through `core_kit::redact`; JSON object keys that name a
//! credential have their string value replaced outright. Call [`redact_value`]
//! on a tool result before it is stored, and [`redact_serializable`] before
//! writing chat history, memory or logs to disk.

use core_kit::redact::{is_secret_name, redact_text, REDACTED};
use serde::Serialize;
use serde_json::Value;

/// Redact `v` (structure preserved, only string leaves change).
pub fn redact_value(v: &Value) -> Value {
    match v {
        Value::String(s) => Value::String(redact_text(s)),
        Value::Array(a) => Value::Array(a.iter().map(redact_value).collect()),
        Value::Object(m) => Value::Object(
            m.iter()
                .map(|(k, v)| match v {
                    Value::String(s) if is_secret_name(k) && !s.is_empty() => {
                        (k.clone(), Value::String(REDACTED.to_string()))
                    }
                    _ => (k.clone(), redact_value(v)),
                })
                .collect(),
        ),
        other => other.clone(),
    }
}

/// Serialize `t`, redact the JSON tree, and return the tree.
pub fn redact_serializable<T: Serialize>(t: &T) -> Value {
    serde_json::to_value(t)
        .map(|v| redact_value(&v))
        .unwrap_or(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn secrets_in_a_tool_result_are_redacted_before_persisting() {
        let result = json!({
            "stdout": "OPENAI_API_KEY=sk-proj-abcdefghijklmnopqrstuvwx\nAKIAIOSFODNN7EXAMPLE\nok line",
            "files": [{"path": ".env", "content": "token: ghp_abcdefghijklmnopqrstuvwxyz0123456789"}],
            "api_key": "plain-secret-value",
            "author": "bob",
            "max_tokens": 5,
        });
        let out = redact_value(&result).to_string();
        for leaked in [
            "sk-proj-abcdef",
            "AKIAIOSFODNN7EXAMPLE",
            "ghp_abcdef",
            "plain-secret-value",
        ] {
            assert!(!out.contains(leaked), "{leaked} leaked: {out}");
        }
        assert!(out.contains("ok line") && out.contains("bob") && out.contains("\"max_tokens\":5"));
    }

    #[test]
    fn chat_history_file_never_contains_secrets() {
        use crate::domain::shell::agent::{AgentThread, ChatMessage};
        let mut t = AgentThread {
            id: "t".into(),
            title: "t".into(),
            ..Default::default()
        };
        t.messages = vec![ChatMessage::user(
            "here is my key sk-ant-api03-abcdefghijklmnopqrstuvwx\nmore",
        )];
        let dir = std::env::temp_dir().join(format!("redact-chat-{}", std::process::id()));
        let path = dir.join("chats.json");
        crate::domain::shell::chat_store::save(&path, &[t]);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("sk-ant-api03"), "{text}");
        assert!(text.contains("more"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
