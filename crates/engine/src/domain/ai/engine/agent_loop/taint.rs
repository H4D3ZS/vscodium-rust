//! Which tool results count as untrusted input for the auto-mode taint guard.
//!
//! Deliberately narrow so auto mode stays useful: ordinary workspace reads,
//! edits and shell output do not taint. Fetched web content, files outside the
//! workspace, MCP results and skill bodies do.
use serde_json::Value;
use std::path::{Component, Path, PathBuf};

const ARG_KEYS: &[&str] = &[
    "path",
    "file_path",
    "filepath",
    "directory",
    "dir",
    "target",
    "paths",
];

fn external_tool(canonical: &str) -> bool {
    matches!(
        canonical,
        "web_fetch"
            | "fetch"
            | "fetch_url"
            | "web_search"
            | "perplexity_ask"
            | "perplexity_reason"
            | "browser_subagent"
            | "browser_read_dom"
            | "browser_get_content_summary"
            | "browser_search"
            | "oast_interactions"
            | "exploit_lookup"
            | "use_skill"
            // Third-party pages that quote real prompt-injection payloads.
            | "search_bounty_kb"
            | "skill"
            | "recall"
    )
}

/// Lexically normalises `p` (no filesystem access, so it also works for new files).
fn clean(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn outside(root: &Path, raw: &str) -> bool {
    let p = Path::new(raw);
    let full = if p.is_absolute() {
        p.to_path_buf()
    } else {
        root.join(p)
    };
    let full = full.canonicalize().unwrap_or_else(|_| clean(&full));
    let root = root.canonicalize().unwrap_or_else(|_| clean(root));
    !full.starts_with(root)
}

fn paths_outside(root: &Path, args: &Value) -> bool {
    ARG_KEYS.iter().any(|k| match args.get(k) {
        Some(Value::String(s)) => outside(root, s),
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(|v| v.as_str())
            .any(|s| outside(root, s)),
        _ => false,
    })
}

/// True when the result of this call should taint the run.
pub(crate) fn taints_context(root: &Path, tool_name: &str, args: &Value) -> bool {
    if crate::domain::ai::mcp_names::parse(tool_name).is_some()
        || !crate::domain::ai::tool_invoker::is_builtin_tool(tool_name)
    {
        return true;
    }
    external_tool(crate::tool_aliases::canonical_tool_name(tool_name)) || paths_outside(root, args)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn workspace_reads_do_not_taint_but_outside_files_web_mcp_skills_do() {
        let root = Path::new("/tmp/ws");
        assert!(!taints_context(
            root,
            "view_file",
            &json!({"path": "src/a.rs"})
        ));
        assert!(!taints_context(
            root,
            "view_file",
            &json!({"path": "/tmp/ws/src/a.rs"})
        ));
        assert!(!taints_context(
            root,
            "run_command",
            &json!({"command": "ls"})
        ));
        assert!(taints_context(
            root,
            "view_file",
            &json!({"path": "../other/x"})
        ));
        assert!(taints_context(
            root,
            "view_file",
            &json!({"path": "/etc/passwd"})
        ));
        assert!(taints_context(
            root,
            "web_fetch",
            &json!({"url": "https://x"})
        ));
        assert!(taints_context(root, "use_skill", &json!({"name": "s"})));
        assert!(taints_context(
            root,
            "search_bounty_kb",
            &json!({"query": "xss"})
        ));
        assert!(taints_context(root, "mcp__srv__t", &json!({})));
        assert!(taints_context(root, "some_unlisted_tool", &json!({})));
    }
}
