//! Hard policy: calls that must ask the user even in auto mode.
//!
//! Reuses S3's credential-path list (`exfil::secret_paths`) and S1's protected
//! path list (`acp::fs::is_protected`); it adds only the argument plumbing.

use crate::domain::acp::fs::is_protected;
use crate::domain::ai::tool_invoker::{classify_tool, ToolLevel};
use crate::domain::exfil::secret_paths::is_secret_path;
use serde_json::Value;
use std::path::{Component, Path, PathBuf};

/// Argument names that carry a path (raw model spelling, before aliasing).
const PATH_KEYS: &[&str] = &[
    "path",
    "file_path",
    "filepath",
    "file",
    "filename",
    "target",
    "TargetFile",
    "AbsolutePath",
    "directory",
    "dir",
    "paths",
    "old_path",
    "new_path",
    "source",
    "destination",
    "dest",
    "cwd",
];
/// Argument names that carry a shell command line or terminal input.
const COMMAND_KEYS: &[&str] = &["command", "cmd", "script", "input", "data", "text", "args"];
/// Shell words that make a protected path in the command a write.
const WRITE_HINTS: &[&str] = &[
    ">", "tee", "cp", "mv", "rm", "sed", "chmod", "ln", "dd", "install", "touch", "mkdir",
];

fn is_shell(canonical: &str) -> bool {
    matches!(
        canonical,
        "run_command"
            | "run_command_safe"
            | "terminal_send_data"
            | "terminal_create"
            | "ghost_test"
    )
}

fn lexical(p: &Path) -> PathBuf {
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

fn resolve(root: &Path, raw: &str) -> Vec<PathBuf> {
    let raw = raw.trim().trim_matches(|c| c == '"' || c == '\'');
    let expanded = match raw.strip_prefix("~/") {
        Some(rest) => std::env::var_os("HOME")
            .map(|h| Path::new(&h).join(rest))
            .unwrap_or_else(|| raw.into()),
        None => PathBuf::from(raw),
    };
    let full = if expanded.is_absolute() {
        expanded
    } else {
        root.join(expanded)
    };
    let mut v = vec![lexical(&full)];
    if let Ok(c) = full.canonicalize() {
        v.push(c);
    }
    // Resolves symlinks on the existing prefix, so `alias/hooks/new` with
    // `alias -> .git` is seen as `.git/hooks/new` even before the file exists.
    if let Ok(c) = core_kit::resolve_within(root, &full) {
        v.push(c);
    }
    v
}

fn string_args<'a>(args: &'a Value, keys: &[&str]) -> Vec<&'a str> {
    let mut out = Vec::new();
    for k in keys {
        match args.get(k) {
            Some(Value::String(s)) => out.push(s.as_str()),
            Some(Value::Array(a)) => out.extend(a.iter().filter_map(|v| v.as_str())),
            _ => {}
        }
    }
    out
}

/// Words of a command line, split on whitespace and shell metacharacters so
/// `cat<.env` and `--file=.env` still expose the path.
fn tokens(cmd: &str) -> Vec<&str> {
    cmd.split(|c: char| c.is_whitespace() || "<>|;&()=,`".contains(c))
        .map(|t| t.trim_matches(|c| c == '"' || c == '\'' || c == '{' || c == '}'))
        .filter(|t| !t.is_empty())
        .collect()
}

/// Secret paths a call touches (file-tool args, or tokens of a shell command).
fn secret_hits(root: &Path, name: &str, args: &Value) -> Vec<PathBuf> {
    let canonical = crate::tool_aliases::canonical_tool_name(name);
    let mut cands: Vec<&str> = string_args(args, PATH_KEYS);
    if is_shell(canonical) {
        for c in string_args(args, COMMAND_KEYS) {
            cands.extend(tokens(c));
        }
    }
    let mut hits = Vec::new();
    for raw in cands {
        for p in resolve(root, raw) {
            if is_secret_path(&p) && !hits.contains(&p) {
                hits.push(p);
            }
        }
    }
    hits
}

fn protected_hit(root: &Path, name: &str, args: &Value) -> Option<PathBuf> {
    let canon_root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let canonical = crate::tool_aliases::canonical_tool_name(name);
    let mut cands: Vec<&str> = Vec::new();
    if is_shell(canonical) {
        for c in string_args(args, COMMAND_KEYS) {
            let t = tokens(c);
            let writes = c.contains('>') || t.iter().any(|w| WRITE_HINTS.contains(w));
            if writes {
                cands.extend(t);
            }
        }
    } else if !matches!(classify_tool(name), ToolLevel::Safe) {
        cands = string_args(args, PATH_KEYS);
    }
    cands
        .into_iter()
        .flat_map(|raw| resolve(root, raw))
        .find(|p| (p.starts_with(root) || p.starts_with(&canon_root)) && is_protected(root, p))
}

/// Why this call must be confirmed no matter the mode, or None.
pub(crate) fn reason(root: &Path, name: &str, args: &Value) -> Option<String> {
    if let Some(p) = secret_hits(root, name, args).first() {
        return Some(format!(
            "Reads a credential file ({}). Secrets are never auto-approved.",
            p.display()
        ));
    }
    protected_hit(root, name, args).map(|p| {
        format!("Writes a protected path ({}): git/agent/editor config, extension host, skills or MCP config.", p.display())
    })
}

/// Secret-file subjects the user just approved, in the form the file tools
/// check them (so the tool does not ask a second time). Shell calls grant nothing.
pub(crate) fn grants(root: &Path, name: &str, args: &Value) -> Vec<String> {
    if is_shell(crate::tool_aliases::canonical_tool_name(name)) {
        return Vec::new();
    }
    secret_hits(root, name, args)
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn r(name: &str, args: Value) -> Option<String> {
        reason(Path::new("/proj"), name, &args)
    }

    #[test]
    fn shell_commands_naming_secrets_ask() {
        for c in [
            "cat .env",
            "type .env",
            "less id_rsa",
            "cat<.env",
            "head -n1 ~/.ssh/config",
            "source \"./.env.local\"",
            "cat a/../.env",
        ] {
            assert!(r("run_command", json!({ "command": c })).is_some(), "{c}");
        }
        for c in ["cat .env.example", "cargo test", "ls src", "echo hello"] {
            assert!(r("run_command", json!({ "command": c })).is_none(), "{c}");
        }
    }

    #[test]
    fn file_tools_on_secret_and_protected_paths_ask() {
        assert!(r("view_file", json!({ "path": ".env" })).is_some());
        assert!(r("read_file", json!({ "file_path": "/proj/keys/server.pem" })).is_some());
        assert!(r("view_file", json!({ "path": "src/lib.rs" })).is_none());
        assert!(r("write_to_file", json!({ "path": ".git/hooks/pre-commit" })).is_some());
        assert!(r(
            "write_to_file",
            json!({ "path": ".claude/skills/x/SKILL.md" })
        )
        .is_some());
        assert!(r("write_to_file", json!({ "path": "app/mcp.json" })).is_some());
        assert!(r("write_to_file", json!({ "path": "src/main.rs" })).is_none());
        // Reading a protected dir is fine; only writes are gated.
        assert!(r("view_file", json!({ "path": ".git/config" })).is_none());
        assert!(r(
            "run_command",
            json!({ "command": "echo x > .git/hooks/pre-commit" })
        )
        .is_some());
        assert!(r("run_command", json!({ "command": "git status" })).is_none());
    }
}

#[cfg(all(test, unix))]
mod alias_tests {
    use super::*;
    use serde_json::json;

    /// A symlink to `.git` must not hide a new hook from the protected-path gate,
    /// and a workspace reached through a symlinked root is still checked.
    #[test]
    fn protected_writes_through_symlinks_ask() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("ws");
        std::fs::create_dir_all(root.join(".git/hooks")).unwrap();
        std::os::unix::fs::symlink(root.join(".git"), root.join("g")).unwrap();
        let alias = tmp.path().join("ws-alias");
        std::os::unix::fs::symlink(&root, &alias).unwrap();
        for r in [&root, &alias] {
            assert!(
                reason(r, "write_to_file", &json!({ "path": "g/hooks/pre-commit" })).is_some(),
                "{r:?}"
            );
            assert!(
                reason(
                    r,
                    "write_to_file",
                    &json!({ "path": ".git/hooks/pre-commit" })
                )
                .is_some(),
                "{r:?}"
            );
            assert!(
                reason(r, "write_to_file", &json!({ "path": "src/new.rs" })).is_none(),
                "{r:?}"
            );
        }
    }
}
