use serde_json::Value;

/// Hard cap so a pathological document cannot produce unbounded diagrams.
pub const MAX_DIAGRAMS: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagram {
    pub title: String,
    pub code: String,
}

fn heading_text(line: &str) -> Option<&str> {
    let t = line.trim_start();
    let hashes = t.chars().take_while(|c| *c == '#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let rest = t[hashes..]
        .strip_prefix(' ')
        .or_else(|| t[hashes..].strip_prefix('\t'))?;
    Some(rest.trim())
}

fn clean_title(raw: &str) -> String {
    // Strip a leading "1. " / "2) " enumerator.
    let digits = raw.chars().take_while(|c| c.is_ascii_digit()).count();
    let rest = &raw[digits..];
    let t = if digits > 0 && (rest.starts_with(". ") || rest.starts_with(") ")) {
        rest[2..].trim_start()
    } else {
        raw
    };
    t.chars().take(80).collect()
}

fn is_mermaid_open(line: &str) -> bool {
    let t = line.trim_start();
    t.strip_prefix("```")
        .is_some_and(|r| r.trim().eq_ignore_ascii_case("mermaid"))
}

/// Find every closed ```mermaid fence. The title is the closest preceding
/// markdown heading, else `Diagram N`.
pub fn extract_diagrams(markdown: &str) -> Vec<Diagram> {
    let mut out = Vec::new();
    let mut heading = String::new();
    let mut cur: Option<Vec<&str>> = None;
    for line in markdown.lines() {
        if let Some(buf) = cur.as_mut() {
            if line.trim_start().starts_with("```") {
                let code = buf.join("\n").trim().to_string();
                cur = None;
                if !code.is_empty() {
                    let title = if heading.is_empty() {
                        format!("Diagram {}", out.len() + 1)
                    } else {
                        clean_title(&heading)
                    };
                    out.push(Diagram { title, code });
                    if out.len() >= MAX_DIAGRAMS {
                        break;
                    }
                }
            } else {
                buf.push(line);
            }
        } else if is_mermaid_open(line) {
            cur = Some(Vec::new());
        } else if let Some(h) = heading_text(line) {
            heading = h.to_string();
        }
    }
    out
}

/// Parse stored tab content: a JSON array of `{title, code}` or raw source.
pub fn parse_diagram_content(content: &str) -> Vec<Diagram> {
    let raw = content.trim();
    if raw.is_empty() {
        return Vec::new();
    }
    if raw.starts_with('[') {
        if let Ok(Value::Array(items)) = serde_json::from_str::<Value>(raw) {
            return items
                .iter()
                .take(MAX_DIAGRAMS)
                .filter_map(|v| {
                    let code = v.get("code")?.as_str()?.to_string();
                    let title = v.get("title").and_then(Value::as_str).unwrap_or("Diagram");
                    Some(Diagram {
                        title: title.to_string(),
                        code,
                    })
                })
                .collect();
        }
    }
    vec![Diagram {
        title: "Diagram".into(),
        code: raw.to_string(),
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_with_heading_titles() {
        let md = "# Intro\n### 1. High-Level\n```mermaid\nflowchart LR\nA-->B\n```\ntext\n```mermaid\ngraph TD\nX-->Y\n```\n";
        let d = extract_diagrams(md);
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].title, "High-Level");
        assert_eq!(d[0].code, "flowchart LR\nA-->B");
        assert_eq!(d[1].title, "High-Level");
    }

    #[test]
    fn default_title_skips_other_fences_and_unclosed() {
        let md = "```rust\nfn x(){}\n```\n```mermaid\nflowchart LR\nA-->B\n```\n```mermaid\ngraph TD\nunclosed";
        let d = extract_diagrams(md);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].title, "Diagram 1");
    }

    #[test]
    fn tab_content_roundtrip() {
        let c = r#"[{"title":"A","code":"graph TD\nA-->B"},{"nope":1}]"#;
        assert_eq!(parse_diagram_content(c).len(), 1);
        assert_eq!(parse_diagram_content("graph TD\nA-->B")[0].title, "Diagram");
        assert!(parse_diagram_content("  ").is_empty());
    }

    #[test]
    fn count_is_capped() {
        let one = "```mermaid\ngraph TD\nA-->B\n```\n";
        assert_eq!(extract_diagrams(&one.repeat(200)).len(), MAX_DIAGRAMS);
    }
}
