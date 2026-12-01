//! Rewriting a request payload to carry retrieved context.

use serde_json::{json, Value};

/// Marker prefixing every injected block, so a re-proxied request can be
/// recognised and not augmented twice.
pub const GIST_MARKER: &str = "[KORTEX-AIM]";

/// Which upstream and request dialect a handler is working in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dialect {
    Ollama,
    OpenAi,
    Anthropic,
}

/// Insert `context` into a payload as a leading system message.
///
/// Always at index 0. Prompt caches key on a prefix, so putting the
/// injected block first keeps the cached region stable across turns
/// instead of invalidating it on every request.
pub fn inject(payload: &mut Value, dialect: Dialect, context: &str) {
    match dialect {
        Dialect::Anthropic => {
            // Anthropic takes a top-level `system`, not a system message.
            let block = json!({
                "type": "text",
                "text": context,
                "cache_control": { "type": "ephemeral" }
            });
            match payload.get_mut("system") {
                Some(Value::String(existing)) => {
                    let merged = format!("{context}\n\n{existing}");
                    payload["system"] = json!([{ "type": "text", "text": merged }]);
                }
                Some(Value::Array(arr)) => arr.insert(0, block),
                _ => payload["system"] = json!([block]),
            }
        }
        Dialect::Ollama | Dialect::OpenAi => {
            if let Some(messages) = payload.get_mut("messages").and_then(|m| m.as_array_mut()) {
                messages.insert(0, json!({ "role": "system", "content": context }));
            } else if let Some(prompt) = payload.get("prompt").and_then(|p| p.as_str()) {
                // Ollama /api/generate has no message list.
                payload["prompt"] = json!(format!("{context}\n\n{prompt}"));
            }
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn injects_a_system_message_at_index_zero_for_openai() {
        let mut p = json!({ "messages": [{ "role": "user", "content": "hi" }] });
        inject(&mut p, Dialect::OpenAi, "CONTEXT");
        let messages = p["messages"].as_array().unwrap();
        assert_eq!(messages[0]["role"], "system");
        assert_eq!(messages[0]["content"], "CONTEXT");
        // The user's own turn must survive untouched.
        assert_eq!(messages[1]["content"], "hi");
    }

    #[test]
    fn injects_into_an_ollama_generate_prompt() {
        let mut p = json!({ "prompt": "explain this" });
        inject(&mut p, Dialect::Ollama, "CONTEXT");
        let prompt = p["prompt"].as_str().unwrap();
        assert!(prompt.starts_with("CONTEXT"));
        assert!(prompt.contains("explain this"));
    }

    #[test]
    fn anthropic_without_system_gets_a_cached_block() {
        let mut p = json!({ "messages": [] });
        inject(&mut p, Dialect::Anthropic, "CTX");
        assert_eq!(p["system"][0]["text"], "CTX");
        assert_eq!(p["system"][0]["cache_control"]["type"], "ephemeral");
    }

    #[test]
    fn anthropic_string_system_is_merged_after_the_context() {
        let mut p = json!({ "system": "be brief" });
        inject(&mut p, Dialect::Anthropic, "CTX");
        assert_eq!(p["system"][0]["text"], "CTX\n\nbe brief");
    }

    #[test]
    fn anthropic_array_system_gets_the_block_prepended() {
        let mut p = json!({ "system": [{ "type": "text", "text": "old" }] });
        inject(&mut p, Dialect::Anthropic, "CTX");
        let sys = p["system"].as_array().unwrap();
        assert_eq!(sys.len(), 2);
        assert_eq!(sys[0]["text"], "CTX");
        assert_eq!(sys[1]["text"], "old");
    }

    #[test]
    fn payload_without_messages_or_prompt_is_left_alone() {
        let mut p = json!({ "model": "m" });
        inject(&mut p, Dialect::OpenAi, "CTX");
        assert_eq!(p, json!({ "model": "m" }));
    }
}
