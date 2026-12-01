use mermaid_rs_renderer::{parse_mermaid_strict, render_strict, ParseError, RenderOptions, Theme};
use std::panic::{catch_unwind, AssertUnwindSafe};

/// One parser diagnostic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diag {
    pub line: Option<u32>,
    pub col: Option<u32>,
    pub message: String,
}

impl std::fmt::Display for Diag {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match (self.line, self.col) {
            (Some(l), Some(c)) => write!(f, "{l}:{c}: {}", self.message),
            (Some(l), None) => write!(f, "line {l}: {}", self.message),
            _ => f.write_str(&self.message),
        }
    }
}

fn to_diag(err: &ParseError) -> Diag {
    let (line, col) = match err {
        ParseError::UnknownParticipant { line, .. } => (Some(*line), None),
        ParseError::UnclosedSubgraph { opened_at, .. } => (Some(*opened_at), None),
        ParseError::UnexpectedToken { line, col, .. }
        | ParseError::InvalidDirective { line, col, .. } => (Some(*line), Some(*col)),
        _ => (None, None),
    };
    Diag {
        line,
        col,
        message: err.to_string(),
    }
}

fn guarded<T>(f: impl FnOnce() -> Result<T, ParseError>) -> Result<T, Vec<Diag>> {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(Ok(v)) => Ok(v),
        Ok(Err(e)) => Err(vec![to_diag(&e)]),
        Err(_) => Err(vec![Diag {
            line: None,
            col: None,
            message: "renderer panicked on this input".into(),
        }]),
    }
}

/// Strict parse. Error text is suitable for feeding back to a model.
pub fn validate(src: &str) -> Result<(), Vec<Diag>> {
    guarded(|| parse_mermaid_strict(src).map(|_| ()))
}

/// Render to a standalone SVG string (the renderer has no scene API in 0.3.x).
pub fn render(src: &str, dark: bool) -> Result<String, Vec<Diag>> {
    let mut opts = RenderOptions::modern();
    if dark {
        opts.theme = Theme::dark();
    }
    guarded(|| render_strict(src, opts))
}

#[cfg(test)]
mod tests {
    use super::*;

    pub const FLOW: &str =
        "flowchart LR\n  A[Start] --> B{Ok?}\n  B -- yes --> C[Done]\n  B -- no --> A";
    pub const SEQ: &str = "sequenceDiagram\n  Alice->>Bob: Hi\n  Bob-->>Alice: Hello";
    pub const CLASS: &str =
        "classDiagram\n  class Animal {\n    +String name\n    +eat()\n  }\n  Animal <|-- Dog";

    #[test]
    fn valid_samples_validate_and_render() {
        for s in [FLOW, SEQ, CLASS] {
            assert!(validate(s).is_ok(), "{s}");
            for dark in [false, true] {
                assert!(render(s, dark).unwrap().contains("<svg"));
            }
        }
    }

    #[test]
    fn broken_samples_report_diags() {
        let e = validate("flowchart LR\nsubgraph X\nA-->B").unwrap_err();
        assert!(!e.is_empty() && !e[0].message.is_empty());
        assert!(render("this is not mermaid at all", false).is_err());
    }
}
