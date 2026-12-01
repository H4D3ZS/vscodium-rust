//! Which tool results count as untrusted input for the auto-mode taint guard.
//!
//! Deliberately narrow so auto mode stays useful: ordinary workspace reads,
//! edits and shell output do not taint. Fetched web content, files outside the
//! workspace, MCP results and skill bodies do.
use serde_json::Value;
use std::path::Path;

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

/// Outside the workspace once `..` and symlinks are resolved; anything that
/// cannot be resolved counts as outside (it taints, which only adds prompts).
fn outside(root: &Path, raw: &str) -> bool {
    core_kit::resolve_within(root, Path::new(raw)).is_err()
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
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        assert!(!taints_context(
            root,
            "view_file",
            &json!({"path": "src/a.rs"})
        ));
        assert!(!taints_context(
            root,
            "view_file",
            &json!({"path": root.join("src/a.rs")})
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

    /// A workspace reached through a symlinked root (macOS `/var`) is still
    /// "inside" for new files; a link pointing outside is outside.
    #[cfg(unix)]
    #[test]
    fn symlinks_are_resolved_before_deciding_inside() {
        let tmp = tempfile::tempdir().unwrap();
        let (ws, other) = (tmp.path().join("ws"), tmp.path().join("other"));
        std::fs::create_dir_all(&ws).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join("notes.txt"), "x").unwrap();
        std::os::unix::fs::symlink(&ws, tmp.path().join("alias")).unwrap();
        std::os::unix::fs::symlink(&other, ws.join("link")).unwrap();
        let alias = tmp.path().join("alias");
        assert!(!taints_context(
            &alias,
            "view_file",
            &json!({"path": "src/new.rs"})
        ));
        assert!(taints_context(
            &ws,
            "view_file",
            &json!({"path": "link/notes.txt"})
        ));
    }
}
