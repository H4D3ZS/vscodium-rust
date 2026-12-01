use super::{render::validate, repair::repair, Diag};

/// At most this many model round-trips after the initial attempt.
pub const MAX_MODEL_RETRIES: usize = 2;

fn prompt(src: &str, errors: &[Diag]) -> String {
    let errs: Vec<String> = errors.iter().map(|d| format!("- {d}")).collect();
    format!(
        "Fix this Mermaid diagram so it parses. Reply with ONLY the corrected \
         Mermaid source in a single ```mermaid fenced block, no commentary.\n\n\
         Parser errors:\n{}\n\nDiagram:\n```mermaid\n{src}\n```",
        errs.join("\n")
    )
}

/// Pull the code out of a model reply (fenced block if present, else raw).
fn extract_reply(reply: &str) -> String {
    // Reasoning models may prepend a <think> block.
    let reply = match reply.rfind("</think>") {
        Some(i) => &reply[i + "</think>".len()..],
        None => reply,
    };
    let found = super::extract_diagrams(reply)
        .into_iter()
        .next()
        .map(|d| d.code);
    found.unwrap_or_else(|| reply.trim().to_string())
}

/// Ask `ask` to fix `src`, feeding parser errors back, up to `max_tries`
/// (capped at [`MAX_MODEL_RETRIES`]). Returns the first source that validates,
/// or the last error set. `ask` receives the full prompt and returns the reply.
pub fn repair_with_model(
    src: &str,
    errors: &[Diag],
    mut ask: impl FnMut(&str) -> String,
    max_tries: usize,
) -> Result<String, Vec<Diag>> {
    let mut current = src.to_string();
    let mut errs = errors.to_vec();
    for _ in 0..max_tries.min(MAX_MODEL_RETRIES) {
        let reply = ask(&prompt(&current, &errs));
        current = repair(&extract_reply(&reply));
        match validate(&current) {
            Ok(()) => return Ok(current),
            Err(e) => errs = e,
        }
    }
    Err(errs)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BAD: &str = "flowchart LR\nsubgraph X\nA-->B";
    const GOOD: &str = "flowchart LR\nsubgraph X\nA-->B\nend";

    #[test]
    fn fixes_on_second_try_with_errors_fed_back() {
        let errs = validate(BAD).unwrap_err();
        let mut calls = 0;
        let mut seen = Vec::new();
        let out = repair_with_model(
            BAD,
            &errs,
            |p| {
                calls += 1;
                seen.push(p.to_string());
                if calls == 1 {
                    "```mermaid\nflowchart LR\nsubgraph Y\nC-->D\n```".into()
                } else {
                    format!("```mermaid\n{GOOD}\n```")
                }
            },
            2,
        );
        assert_eq!(out.unwrap(), GOOD);
        assert_eq!(calls, 2);
        assert!(seen[0].contains("Parser errors") && seen[0].contains(&errs[0].message));
    }

    #[test]
    fn retries_are_capped() {
        let errs = validate(BAD).unwrap_err();
        let mut calls = 0;
        let out = repair_with_model(
            BAD,
            &errs,
            |_| {
                calls += 1;
                BAD.into()
            },
            10,
        );
        assert!(out.is_err());
        assert_eq!(calls, MAX_MODEL_RETRIES);
    }
}
