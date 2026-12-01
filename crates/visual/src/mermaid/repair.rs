//! Ports of the old TS `repairMermaid` / `aggressiveRepairMermaid`.

use regex::{Captures, Regex};
use std::sync::OnceLock;

fn re(cell: &'static OnceLock<Regex>, pat: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pat).expect("static regex"))
}

macro_rules! rx {
    ($pat:expr) => {{
        static C: OnceLock<Regex> = OnceLock::new();
        re(&C, $pat)
    }};
}

/// Fix common mistakes small models make so the diagram parses. Conservative.
pub fn repair(code: &str) -> String {
    if code.is_empty() {
        return String::new();
    }
    // Stray markdown fences left inside the block.
    let mut c = rx!(r"(?mi)^\s*```(?:mermaid)?\s*$")
        .replace_all(code, "")
        .into_owned();
    // Model-injected %%{init}%% directives (the viewer owns the theme).
    c = rx!(r"(?s)%%\{.*?\}%%").replace_all(&c, "").into_owned();
    // `classDef name [shape]` / `style name [..]` are invalid bracket forms.
    c = rx!(r"(?mi)(^\s*classDef\s+\S+)\s*\[[^\]]*\]\s*;?")
        .replace_all(&c, "${1} fill:#1e293b,stroke:#6366f1,color:#e5e9f0;")
        .into_owned();
    c = rx!(r"(?mi)(^\s*style\s+\S+)\s*\[[^\]]*\]\s*;?")
        .replace_all(&c, "${1} fill:#1e293b,stroke:#6366f1;")
        .into_owned();
    // `title`/`subtitle` are not valid inside flowcharts.
    if rx!(r"(?i)^\s*(flowchart|graph)\b").is_match(&c) {
        c = rx!(r"(?mi)^\s*(title|subtitle)\s+(.+)$")
            .replace_all(&c, "%% ${1}: ${2}")
            .into_owned();
    }
    // `DB[(( .. ))]` -> `DB[( .. )]`.
    c = rx!(r"\[\(\(+").replace_all(&c, "[(").into_owned();
    c = rx!(r"\)\)+\]").replace_all(&c, ")]").into_owned();
    // `subgraph ID ["T"]` -> `subgraph ID["T"]`.
    c = rx!(r"(?mi)^(\s*subgraph\s+[A-Za-z0-9_]+)\s+(\[)")
        .replace_all(&c, "${1}${2}")
        .into_owned();
    // `subgraph "Title"` (no id) gets a generated one.
    let snapshot = c.clone();
    c = rx!(r#"(?mi)^(\s*subgraph)\s+("[^"]+")\s*$"#)
        .replace_all(&snapshot, |caps: &Captures| {
            let off = caps.get(0).map_or(0, |m| m.start());
            let n = snapshot[..off]
                .to_ascii_lowercase()
                .matches("subgraph")
                .count();
            format!("{} sg_{}[{}]", &caps[1], n, &caps[2])
        })
        .into_owned();
    // Stray HTML tags inside labels, keeping <br>. Link syntax `<--` survives
    // because a tag must start with a letter or `/`.
    c = rx!(r"</?\p{L}[^>]*>")
        .replace_all(&c, strip_tag)
        .into_owned();
    c.trim().to_string()
}

fn strip_tag(caps: &Captures) -> String {
    let t = &caps[0];
    let name: String = t
        .trim_start_matches('<')
        .trim_start_matches('/')
        .chars()
        .take_while(|c| c.is_alphanumeric())
        .collect();
    if name.eq_ignore_ascii_case("br") {
        t.to_string()
    } else {
        String::new()
    }
}

/// Last resort: drop styling and exotic shapes, keep structure and labels.
pub fn aggressive_repair(code: &str) -> String {
    let mut c = repair(code);
    c = rx!(r"(?mi)^\s*(classDef|class|style|linkStyle)\b.*$")
        .replace_all(&c, "")
        .into_owned();
    c = rx!(r":::[A-Za-z0-9_]+").replace_all(&c, "").into_owned();
    c = rx!(r"\(\[([^\]]*?)\]\)")
        .replace_all(&c, "[$1]")
        .into_owned();
    c = rx!(r"\[\(([^)]*?)\)\]")
        .replace_all(&c, "[$1]")
        .into_owned();
    c = rx!(r"\(\(([^)]*?)\)\)")
        .replace_all(&c, "[$1]")
        .into_owned();
    c = rx!(r"\{\{([^}]*?)\}\}")
        .replace_all(&c, "[$1]")
        .into_owned();
    c = rx!(r"\{([^}]*?)\}").replace_all(&c, "[$1]").into_owned();
    c.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_fences_directives_and_tags() {
        let src =
            "```mermaid\n%%{init: {'theme':'dark'}}%%\nflowchart LR\nA[<b>x</b><br/>y] <--> B\n```";
        let out = repair(src);
        assert!(!out.contains("```") && !out.contains("%%{"));
        assert!(out.contains("A[x<br/>y] <--> B"), "{out}");
    }

    #[test]
    fn fixes_subgraph_and_cylinder() {
        let out =
            repair("flowchart TD\nsubgraph S1 [\"Title\"]\nDB[((d))]\nend\nsubgraph \"Bare\"\nend");
        assert!(out.contains("subgraph S1[\"Title\"]"), "{out}");
        assert!(out.contains("DB[(d)]"), "{out}");
        assert!(out.contains("subgraph sg_"), "{out}");
    }

    #[test]
    fn flowchart_title_becomes_comment_and_classdef_fixed() {
        let out = repair("flowchart TD\ntitle Hello\nclassDef x [shape:diamond]");
        assert!(out.contains("%% title: Hello"));
        assert!(out.contains("classDef x fill:#1e293b"));
    }

    #[test]
    fn aggressive_collapses_shapes() {
        let out = aggressive_repair(
            "flowchart TD\nA{ok}:::hot --> B((c))\nclassDef hot fill:#f00\nstyle A fill:#fff",
        );
        assert_eq!(out, "flowchart TD\nA[ok] --> B[c]");
    }
}
