use super::*;
use serde_json::json;

#[test]
fn extract_chat_prefix_returns_none_when_messages_field_missing() {
    let body = json!({ "model": "test" });
    assert!(extract_chat_prefix_text(&body).is_none());
}

#[test]
fn extract_chat_prefix_returns_none_for_empty_messages() {
    let body = json!({ "messages": [] });
    assert!(extract_chat_prefix_text(&body).is_none());
}

#[test]
fn extract_chat_prefix_returns_none_when_only_one_message() {
    // Only a single user turn -> nothing to use as a prefix; the proxy
    // must short-circuit and forward as-is.
    let body = json!({ "messages": [{"role": "user", "content": "hi"}] });
    assert!(extract_chat_prefix_text(&body).is_none());
}

#[test]
fn extract_chat_prefix_drops_trailing_user_turn() {
    let body = json!({
        "messages": [
            {"role": "system", "content": "you are helpful"},
            {"role": "user",   "content": "first question"},
            {"role": "assistant", "content": "first answer"},
            {"role": "user",   "content": "follow-up — this must NOT be in the prefix"},
        ]
    });
    let prefix = extract_chat_prefix_text(&body).expect("must produce a prefix");
    assert!(prefix.contains("<system>you are helpful</system>"));
    assert!(prefix.contains("<user>first question</user>"));
    assert!(prefix.contains("<assistant>first answer</assistant>"));
    // The trailing user turn must be excluded — it's the suffix.
    assert!(!prefix.contains("follow-up"));
}

#[test]
fn extract_chat_prefix_tolerates_missing_role_or_content() {
    let body = json!({
        "messages": [
            {"content": "no role"},
            {"role": "assistant"},
            {"role": "user", "content": "ignore me"},
        ]
    });
    let prefix = extract_chat_prefix_text(&body).expect("should still produce a prefix");
    // Default role for the first message is "user"; second has empty content.
    assert!(prefix.contains("<user>no role</user>"));
    assert!(prefix.contains("<assistant></assistant>"));
    // Trailing message dropped.
    assert!(!prefix.contains("ignore me"));
}
