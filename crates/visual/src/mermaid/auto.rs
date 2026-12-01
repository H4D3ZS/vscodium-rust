use super::{aggressive_repair, render, repair, Diag};

/// Which automatic fix (if any) was needed to get a diagram to render.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fix {
    None,
    Heuristic,
    /// Styling and exotic shapes were dropped to keep the structure.
    Aggressive,
}

#[derive(Debug, Clone)]
pub struct Rendered {
    pub svg: String,
    /// The source that actually rendered (differs from the input when fixed).
    pub code: String,
    pub fix: Fix,
}

/// Render `src`; on a parse error retry with [`repair`], then
/// [`aggressive_repair`]. On failure returns the diagnostics for the
/// *original* source so the user sees what they wrote.
pub fn render_auto(src: &str, dark: bool) -> Result<Rendered, Vec<Diag>> {
    let first = match render(src, dark) {
        Ok(svg) => {
            return Ok(Rendered {
                svg,
                code: src.to_string(),
                fix: Fix::None,
            })
        }
        Err(e) => e,
    };
    for (fix, code) in [
        (Fix::Heuristic, repair(src)),
        (Fix::Aggressive, aggressive_repair(src)),
    ] {
        if code != src {
            if let Ok(svg) = render(&code, dark) {
                return Ok(Rendered { svg, code, fix });
            }
        }
    }
    Err(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_source_needs_no_fix() {
        assert_eq!(
            render_auto("flowchart LR\nA-->B", false).unwrap().fix,
            Fix::None
        );
    }

    #[test]
    fn fenced_source_is_healed() {
        let r = render_auto("```mermaid\nflowchart LR\nA-->B\n```", false).unwrap();
        assert_eq!(r.fix, Fix::Heuristic);
        assert!(!r.code.contains("```"));
    }

    #[test]
    fn hopeless_source_reports_original_errors() {
        assert!(render_auto("flowchart LR\nsubgraph X\nA-->B", false).is_err());
    }
}
