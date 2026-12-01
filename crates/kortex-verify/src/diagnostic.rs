//! Compiler diagnostics as parsed from `cargo check --message-format=json`.

use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct Diagnostic {
    pub message: String,
    pub level: String,
    /// First source location for this diagnostic, if it has one.
    ///
    /// Populated from cargo's `spans` array — see `Diagnostic::from_cargo`.
    /// Deserializing this field directly from cargo JSON does not work:
    /// the field there is `spans` (a list), so a `span` field silently
    /// stays `None` and every error reaches the model with no location.
    pub span: Option<Span>,
}

impl Diagnostic {
    /// Build from one cargo `compiler-message` payload.
    ///
    /// Prefers the span cargo marked `is_primary` — for a borrow error
    /// the primary span is the offending use, while the first span in
    /// the list is often the earlier binding, which points the model at
    /// the wrong line.
    pub fn from_cargo(message: &serde_json::Value) -> Option<Self> {
        let text = message.get("message")?.as_str()?.to_string();
        let level = message.get("level")?.as_str()?.to_string();

        let spans = message.get("spans").and_then(|s| s.as_array());
        let span = spans.and_then(|spans| {
            spans
                .iter()
                .find(|s| s.get("is_primary").and_then(|p| p.as_bool()) == Some(true))
                .or_else(|| spans.first())
                .and_then(|s| {
                    Some(Span {
                        file_name: s.get("file_name")?.as_str()?.to_string(),
                        line_start: s.get("line_start")?.as_u64()? as usize,
                        column_start: s.get("column_start")?.as_u64()? as usize,
                    })
                })
        });

        Some(Diagnostic { message: text, level, span })
    }
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct Span {
    pub file_name: String,
    pub line_start: usize,
    pub column_start: usize,
}

/// Score a set of diagnostics from 0.0 to 1.0: 1.0 when there are none, 0.0 as
/// soon as any is an error, otherwise `1 - 0.1 * n` (floored at 0.1) for `n`
/// warnings.
pub fn score(diagnostics: &[Diagnostic]) -> f32 {
    if diagnostics.is_empty() {
        return 1.0;
    }
    if diagnostics.iter().any(|d| d.level == "error") {
        return 0.0;
    }
    (1.0 - diagnostics.len() as f32 * 0.1).max(0.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn diag(level: &str) -> Diagnostic {
        Diagnostic { message: "m".into(), level: level.into(), span: None }
    }

    #[test]
    fn score_is_one_when_clean() {
        assert_eq!(score(&[]), 1.0);
    }

    #[test]
    fn any_error_scores_zero() {
        assert_eq!(score(&[diag("warning"), diag("error")]), 0.0);
    }

    #[test]
    fn warnings_reduce_score_with_a_floor() {
        assert!((score(&[diag("warning")]) - 0.9).abs() < 1e-6);
        let many: Vec<_> = (0..20).map(|_| diag("warning")).collect();
        assert!((score(&many) - 0.1).abs() < 1e-6);
    }

    #[test]
    fn from_cargo_prefers_the_primary_span() {
        let msg = serde_json::json!({
            "message": "borrow", "level": "error",
            "spans": [
                {"file_name": "a.rs", "line_start": 1, "column_start": 2, "is_primary": false},
                {"file_name": "b.rs", "line_start": 7, "column_start": 3, "is_primary": true}
            ]
        });
        let d = Diagnostic::from_cargo(&msg).unwrap();
        let span = d.span.unwrap();
        assert_eq!((span.file_name.as_str(), span.line_start, span.column_start), ("b.rs", 7, 3));
    }

    #[test]
    fn from_cargo_rejects_a_message_without_text() {
        assert!(Diagnostic::from_cargo(&serde_json::json!({"level": "error"})).is_none());
    }
}
