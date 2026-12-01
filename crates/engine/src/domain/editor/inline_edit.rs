//! Cmd-K inline edit: ask the local model to rewrite a selection.
//!
//! Chat endpoint (instruction-following), unlike ghost text which uses raw
//! `/v1/completions`. The model is resolved through `lemonade::model_for_role_or_at` (Edit role),
//! so only an already-loaded model is used; nothing is loaded here.

use serde::{Deserialize, Serialize};
use std::time::Duration;

use crate::domain::ai::lemonade::{model_for_role_or_at, ModelRole};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(90);
/// Context either side of the selection is capped so a huge file cannot blow the
/// context window.
const CONTEXT_CHARS: usize = 3_000;

#[derive(Debug, Deserialize, Serialize, Clone, Default)]
pub struct InlineEditArgs {
    pub instruction: String,
    pub selection: String,
    #[serde(default)]
    pub before: String,
    #[serde(default)]
    pub after: String,
    #[serde(default)]
    pub language: String,
    #[serde(default)]
    pub base_url: Option<String>,
    /// Explicit model id; otherwise the best loaded edit-capable model.
    #[serde(default)]
    pub model: Option<String>,
}

fn clip_tail(s: &str, n: usize) -> &str {
    if s.len() <= n {
        return s;
    }
    let mut i = s.len() - n;
    while !s.is_char_boundary(i) {
        i += 1;
    }
    &s[i..]
}

fn clip_head(s: &str, n: usize) -> &str {
    if s.len() <= n {
        return s;
    }
    let mut i = n;
    while !s.is_char_boundary(i) {
        i -= 1;
    }
    &s[..i]
}

/// Build the chat messages for an edit request.
pub fn build_edit_messages(args: &InlineEditArgs) -> serde_json::Value {
    let system = "You are a code editing engine. Rewrite the SELECTION according to the \
        INSTRUCTION. Reply with ONLY the replacement code for the selection: no explanations, \
        no markdown fences, no surrounding context. Keep the original indentation style.";
    let user = format!(
        "Language: {lang}\n\nCODE BEFORE SELECTION:\n{before}\n\nSELECTION:\n{sel}\n\n\
         CODE AFTER SELECTION:\n{after}\n\nINSTRUCTION: {ins}",
        lang = args.language,
        before = clip_tail(&args.before, CONTEXT_CHARS),
        sel = args.selection,
        after = clip_head(&args.after, CONTEXT_CHARS),
        ins = args.instruction,
    );
    serde_json::json!([
        { "role": "system", "content": system },
        { "role": "user", "content": user },
    ])
}

/// Strip `<think>` blocks and markdown fences a chat model wraps its answer in.
pub fn sanitize_edit(raw: &str) -> String {
    let mut out = raw.to_string();
    while let (Some(a), Some(b)) = (out.find("<think>"), out.find("</think>")) {
        if b < a {
            break;
        }
        out.replace_range(a..b + "</think>".len(), "");
    }
    let trimmed = out.trim_matches(|c| c == '\n' || c == '\r');
    if let Some(rest) = trimmed.trim_start().strip_prefix("```") {
        let body = rest.split_once('\n').map(|(_, r)| r).unwrap_or("");
        let body = body.rsplit_once("```").map(|(b, _)| b).unwrap_or(body);
        return body.trim_end_matches(['\n', '\r']).to_string();
    }
    trimmed.to_string()
}

/// Rewrite `args.selection`. Returns the replacement text.
pub async fn edit_selection(args: InlineEditArgs) -> Result<String, String> {
    if args.instruction.trim().is_empty() {
        return Err("empty instruction".into());
    }
    let client = reqwest::Client::new();
    let base = args.base_url.clone().unwrap_or_else(|| {
        std::env::var("LEMONADE_URL").unwrap_or_else(|_| "http://localhost:13305".to_string())
    });
    let model = match args.model.clone() {
        Some(m) => m,
        // The existing Lemonade role resolver: only a model that is already
        // resident is returned, never a load.
        None => {
            let m = model_for_role_or_at(ModelRole::Edit, "", &base).await;
            if m.is_empty() {
                return Err("no local model is loaded".into());
            }
            m
        }
    };
    let body = serde_json::json!({
        "model": model,
        "messages": build_edit_messages(&args),
        "temperature": 0.2,
        "stream": false,
    });
    let resp = client
        .post(format!(
            "{}/v1/chat/completions",
            base.trim_end_matches('/')
        ))
        .json(&body)
        .timeout(REQUEST_TIMEOUT)
        .send()
        .await
        .map_err(|e| format!("request failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("model server returned {}", resp.status()));
    }
    let json = resp
        .json::<serde_json::Value>()
        .await
        .map_err(|e| format!("bad response: {e}"))?;
    let raw = json["choices"][0]["message"]["content"]
        .as_str()
        .ok_or("empty model response")?;
    let out = sanitize_edit(raw);
    if out.trim().is_empty() {
        return Err("model returned nothing".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fences_and_think_blocks_are_stripped() {
        assert_eq!(sanitize_edit("```rust\nlet a = 1;\n```"), "let a = 1;");
        assert_eq!(
            sanitize_edit("<think>hmm</think>\nlet a = 1;"),
            "let a = 1;"
        );
        assert_eq!(sanitize_edit("let a = 1;"), "let a = 1;");
    }

    #[test]
    fn prompt_carries_instruction_and_selection() {
        let m = build_edit_messages(&InlineEditArgs {
            instruction: "make it pub".into(),
            selection: "fn f() {}".into(),
            ..Default::default()
        });
        let user = m[1]["content"].as_str().unwrap();
        assert!(user.contains("make it pub") && user.contains("fn f() {}"));
    }
}
