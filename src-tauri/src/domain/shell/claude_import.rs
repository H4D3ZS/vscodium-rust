//! Import existing Claude Code sessions as conversations.
//!
//! Claude Code keeps every session as JSONL under
//! `~/.claude/projects/<mangled-cwd>/<session-id>.jsonl`. Someone moving to
//! this IDE has months of real work in there, and the alternative to reading it
//! is losing it. Upstream ports the same thing from its own CLI.
//!
//! The format carries a lot that is not conversation — hook output, file-history
//! snapshots, queue operations, mode switches — so this takes the four things
//! that reconstruct a transcript (`user`, `assistant`, `ai-title`, and the
//! `cwd` the entries carry) and ignores the rest rather than failing on it.
//!
//! Written against real session files, not a guess at the schema, and the
//! parser is pure so the shapes stay covered by tests.

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::agent::{AgentThread, ChatMessage, ChatToolCall, MessageRole};

/// A session file on disk, before it is parsed.
#[derive(Clone, Debug, PartialEq)]
pub struct SessionFile {
    pub path: PathBuf,
    /// The session id, which is the file stem.
    pub id: String,
    /// Modification time in unix seconds, for "most recent first".
    pub modified: i64,
}

/// Where Claude Code keeps its sessions.
pub fn default_root() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join(".claude").join("projects"))
}

/// Every session file under `root`, newest first.
///
/// The per-project directory name is the working directory with separators
/// replaced by `-`, which is **not** reversible — a path that already contains
/// `-` decodes ambiguously. So the directory name is only ever used for
/// grouping; the real `cwd` is read out of the entries themselves.
pub fn list_sessions(root: &Path) -> Vec<SessionFile> {
    let mut out = Vec::new();
    let Ok(projects) = std::fs::read_dir(root) else {
        return out;
    };
    for project in projects.filter_map(Result::ok) {
        let Ok(files) = std::fs::read_dir(project.path()) else {
            continue;
        };
        for f in files.filter_map(Result::ok) {
            let path = f.path();
            if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                continue;
            }
            let id = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            if id.is_empty() {
                continue;
            }
            let modified = f
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            out.push(SessionFile { path, id, modified });
        }
    }
    out.sort_by(|a, b| b.modified.cmp(&a.modified).then(a.id.cmp(&b.id)));
    out
}

/// ISO-8601 (`2026-10-11T17:46:49.929Z`) to unix seconds.
///
/// Hand-rolled rather than pulling the value through a date parser: the format
/// is fixed, and a session whose timestamp fails to parse should still import
/// with an unknown time rather than being dropped.
fn iso_to_unix(ts: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(ts)
        .ok()
        .map(|d| d.timestamp())
}

/// Visible text from a message's `content`, which is either a bare string
/// (user turns) or a list of blocks (assistant turns).
fn content_text(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
            .filter_map(|b| b.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// The model's thinking, when the session recorded any.
fn content_thinking(content: &Value) -> Option<String> {
    let blocks = content.as_array()?;
    let joined: Vec<&str> = blocks
        .iter()
        .filter(|b| b.get("type").and_then(Value::as_str) == Some("thinking"))
        .filter_map(|b| b.get("thinking").and_then(Value::as_str))
        .filter(|t| !t.trim().is_empty())
        .collect();
    (!joined.is_empty()).then(|| joined.join("\n"))
}

fn content_tool_calls(content: &Value) -> Vec<ChatToolCall> {
    content
        .as_array()
        .map(|blocks| {
            blocks
                .iter()
                .filter(|b| b.get("type").and_then(Value::as_str) == Some("tool_use"))
                .map(|b| ChatToolCall {
                    name: b
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("tool")
                        .to_string(),
                    args: b
                        .get("input")
                        .map(|i| i.to_string())
                        .unwrap_or_default(),
                    // The result arrives in a later `user` entry as a
                    // `tool_result` block; pairing them up is more bookkeeping
                    // than an imported transcript needs, and an unpaired call
                    // still shows what the agent did.
                    output: None,
                    completed: true,
                    duration_ms: None,
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Rebuild one conversation from a session's JSONL.
///
/// Returns `None` when the file holds no actual turns — a session that only
/// recorded mode switches is not a conversation.
pub fn parse_session(jsonl: &str, session_id: &str) -> Option<AgentThread> {
    let mut messages: Vec<ChatMessage> = Vec::new();
    let mut title: Option<String> = None;
    let mut workspace: Option<PathBuf> = None;
    let mut first_ts: Option<i64> = None;
    let mut last_ts: Option<i64> = None;

    for line in jsonl.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        // One corrupt line must not lose the rest of the session: these files
        // are appended to live and the last line can be a partial write.
        let Ok(entry) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let kind = entry.get("type").and_then(Value::as_str).unwrap_or("");

        // The newest `ai-title` wins; it is rewritten as the session goes on.
        if kind == "ai-title" {
            if let Some(t) = entry.get("aiTitle").and_then(Value::as_str) {
                if !t.trim().is_empty() {
                    title = Some(t.trim().to_string());
                }
            }
            continue;
        }

        if kind != "user" && kind != "assistant" {
            continue;
        }
        // Sidechain entries are sub-agent traffic, not the conversation the
        // user had.
        if entry.get("isSidechain").and_then(Value::as_bool) == Some(true) {
            continue;
        }

        if workspace.is_none() {
            workspace = entry
                .get("cwd")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(PathBuf::from);
        }
        if let Some(ts) = entry.get("timestamp").and_then(Value::as_str).and_then(iso_to_unix) {
            first_ts.get_or_insert(ts);
            last_ts = Some(ts);
        }

        let Some(content) = entry.get("message").and_then(|m| m.get("content")) else {
            continue;
        };
        let text = content_text(content);
        let tool_calls = content_tool_calls(content);
        let thinking = content_thinking(content);

        // An assistant turn that only called tools has no text but is still
        // part of the transcript; an empty user turn is not.
        if text.trim().is_empty() && tool_calls.is_empty() && thinking.is_none() {
            continue;
        }

        let mut msg = if kind == "user" {
            ChatMessage::user(text)
        } else {
            let mut m = ChatMessage::user(text);
            m.is_user = false;
            m.role = MessageRole::Assistant;
            m
        };
        msg.tool_calls = tool_calls;
        msg.thoughts = thinking;
        messages.push(msg);
    }

    if messages.is_empty() {
        return None;
    }

    let updated_at = last_ts.unwrap_or(0);
    let title = title.unwrap_or_else(|| {
        // Same fallback the native titler uses: the first thing the user said.
        messages
            .iter()
            .find(|m| m.is_user)
            .map(|m| {
                let line = m.text.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
                let short: String = line.chars().take(60).collect();
                if line.chars().count() > 60 {
                    format!("{short}…")
                } else {
                    short
                }
            })
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "Imported session".to_string())
    });

    Some(AgentThread {
        // Prefixed so an import cannot collide with a native thread id, and so
        // re-importing replaces rather than duplicates.
        id: format!("claude-{session_id}"),
        title,
        created_at: first_ts
            .map(|t| t.to_string())
            .unwrap_or_default(),
        messages,
        updated_at,
        pinned: false,
        archived: false,
        workspace,
    })
}

/// What an import did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImportReport {
    pub imported: usize,
    pub replaced: usize,
    pub skipped_empty: usize,
    pub unreadable: usize,
}

/// Import every session under `root` into `threads`.
///
/// Re-importing is safe: a session already present is replaced in place rather
/// than added again, so running this twice does not double the history.
pub fn import_all(root: &Path, threads: &mut Vec<AgentThread>) -> ImportReport {
    let mut report = ImportReport::default();

    for file in list_sessions(root) {
        let Ok(text) = std::fs::read_to_string(&file.path) else {
            report.unreadable += 1;
            continue;
        };
        match parse_session(&text, &file.id) {
            Some(thread) => {
                match threads.iter().position(|t| t.id == thread.id) {
                    Some(i) => {
                        // Keep the user's own flags: they pinned or archived
                        // this after importing it last time.
                        let pinned = threads[i].pinned;
                        let archived = threads[i].archived;
                        threads[i] = AgentThread {
                            pinned,
                            archived,
                            ..thread
                        };
                        report.replaced += 1;
                    }
                    None => {
                        threads.push(thread);
                        report.imported += 1;
                    }
                }
            }
            None => report.skipped_empty += 1,
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Shaped exactly like the real files: a pile of non-conversation entry
    /// types around the turns.
    const SESSION: &str = r#"
{"type":"last-prompt","leafUuid":"x","sessionId":"s1"}
{"type":"mode","mode":"normal","sessionId":"s1"}
{"type":"user","cwd":"/Users/x/project","timestamp":"2026-10-11T17:46:49.929Z","message":{"role":"user","content":"fix the timeout"}}
{"type":"assistant","timestamp":"2026-10-11T17:46:56.144Z","message":{"role":"assistant","content":[{"type":"thinking","thinking":"check the config first"},{"type":"text","text":"Looking at it now."},{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"grep timeout"}}]}}
{"type":"attachment","content":"hook output nobody wants"}
{"type":"ai-title","aiTitle":"Timeout investigation","sessionId":"s1"}
{"type":"file-history-snapshot","messageId":"m"}
{"type":"user","timestamp":"2026-10-11T17:47:10.000Z","message":{"role":"user","content":"thanks"}}
"#;

    #[test]
    fn rebuilds_a_transcript_from_a_real_shaped_session() {
        let t = parse_session(SESSION, "s1").expect("has turns");

        assert_eq!(t.id, "claude-s1");
        // The recorded title wins over a first-message fallback.
        assert_eq!(t.title, "Timeout investigation");
        assert_eq!(t.workspace, Some(PathBuf::from("/Users/x/project")));
        assert_eq!(t.messages.len(), 3);

        assert!(t.messages[0].is_user);
        assert_eq!(t.messages[0].text, "fix the timeout");

        let a = &t.messages[1];
        assert!(!a.is_user);
        assert_eq!(a.role, MessageRole::Assistant);
        assert_eq!(a.text, "Looking at it now.");
        assert_eq!(a.thoughts.as_deref(), Some("check the config first"));
        assert_eq!(a.tool_calls.len(), 1);
        assert_eq!(a.tool_calls[0].name, "Bash");
        assert!(a.tool_calls[0].args.contains("grep timeout"));

        // Timestamps become the thread's ordering key.
        assert_eq!(t.updated_at, 1791740830, "last turn's time");
        assert!(t.updated_at > t.created_at.parse::<i64>().unwrap());
    }

    #[test]
    fn non_conversation_entry_types_are_ignored_not_failed_on() {
        // These files are mostly hook output, mode switches and snapshots.
        let noise = r#"
{"type":"mode","mode":"normal"}
{"type":"attachment","content":"x"}
{"type":"queue-operation","op":"push"}
{"type":"cost-state","cost":1}
"#;
        assert!(parse_session(noise, "s2").is_none(), "no turns, no thread");
    }

    #[test]
    fn a_partial_last_line_does_not_lose_the_session() {
        // The file is appended to live, so the tail can be half-written.
        let truncated = format!(
            "{SESSION}\n{{\"type\":\"assistant\",\"message\":{{\"content\":[{{\"type\":\"te"
        );
        let t = parse_session(&truncated, "s1").expect("earlier turns survive");
        assert_eq!(t.messages.len(), 3);
    }

    #[test]
    fn falls_back_to_the_first_user_message_for_a_title() {
        let no_title = r#"
{"type":"user","timestamp":"2026-10-11T17:46:49.929Z","message":{"role":"user","content":"why does the build hang on vulkan"}}
"#;
        let t = parse_session(no_title, "s3").unwrap();
        assert_eq!(t.title, "why does the build hang on vulkan");

        // A long first message is truncated rather than used whole.
        let long = format!(
            r#"{{"type":"user","message":{{"role":"user","content":"{}"}}}}"#,
            "x".repeat(200)
        );
        let t = parse_session(&long, "s4").unwrap();
        assert!(t.title.ends_with('…'));
        assert!(t.title.chars().count() <= 61);
    }

    #[test]
    fn sidechain_entries_are_left_out() {
        // Sub-agent traffic is not the conversation the user had.
        let with_sidechain = r#"
{"type":"user","message":{"role":"user","content":"main question"}}
{"type":"assistant","isSidechain":true,"message":{"role":"assistant","content":[{"type":"text","text":"subagent chatter"}]}}
"#;
        let t = parse_session(with_sidechain, "s5").unwrap();
        assert_eq!(t.messages.len(), 1);
        assert_eq!(t.messages[0].text, "main question");
    }

    #[test]
    fn a_tool_only_assistant_turn_is_kept_but_an_empty_one_is_not() {
        let mixed = r#"
{"type":"user","message":{"role":"user","content":"go"}}
{"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","id":"t","name":"Read","input":{"path":"a.rs"}}]}}
{"type":"assistant","message":{"role":"assistant","content":[]}}
{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"   "}]}}
"#;
        let t = parse_session(mixed, "s6").unwrap();
        assert_eq!(t.messages.len(), 2, "the tool-only turn counts, the blanks do not");
        assert_eq!(t.messages[1].tool_calls[0].name, "Read");
    }

    #[test]
    fn an_empty_thinking_block_is_not_recorded_as_thoughts() {
        // Real sessions contain `{"type":"thinking","thinking":""}` entries.
        let s = r#"
{"type":"assistant","message":{"role":"assistant","content":[{"type":"thinking","thinking":""},{"type":"text","text":"hi"}]}}
"#;
        let t = parse_session(s, "s7").unwrap();
        assert_eq!(t.messages[0].thoughts, None);
    }

    #[test]
    fn importing_twice_replaces_rather_than_duplicates() {
        let dir = std::env::temp_dir().join(format!("claude-import-{}", std::process::id()));
        let project = dir.join("-Users-x-project");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(project.join("s1.jsonl"), SESSION).unwrap();
        // A session with nothing in it is reported, not imported.
        std::fs::write(project.join("empty.jsonl"), "{\"type\":\"mode\"}\n").unwrap();

        let mut threads: Vec<AgentThread> = Vec::new();
        let r = import_all(&dir, &mut threads);
        assert_eq!((r.imported, r.replaced, r.skipped_empty), (1, 0, 1));
        assert_eq!(threads.len(), 1);

        // The user pins it, then imports again.
        threads[0].pinned = true;
        let r = import_all(&dir, &mut threads);
        assert_eq!((r.imported, r.replaced), (0, 1));
        assert_eq!(threads.len(), 1, "no duplicate");
        assert!(threads[0].pinned, "the user's own flag survived the re-import");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sessions_are_listed_newest_first_and_non_jsonl_is_skipped() {
        let dir = std::env::temp_dir().join(format!("claude-list-{}", std::process::id()));
        let project = dir.join("-p");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(project.join("a.jsonl"), "{}").unwrap();
        std::fs::write(project.join("notes.md"), "ignore me").unwrap();

        let found = list_sessions(&dir);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, "a");

        // A root that does not exist is empty, not an error.
        assert!(list_sessions(&dir.join("nope")).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn timestamps_parse_and_a_bad_one_does_not_drop_the_turn() {
        assert_eq!(iso_to_unix("2026-10-11T17:46:49.929Z"), Some(1791740809));
        assert_eq!(iso_to_unix("not a date"), None);

        let s = r#"
{"type":"user","timestamp":"nonsense","message":{"role":"user","content":"still here"}}
"#;
        let t = parse_session(s, "s8").unwrap();
        assert_eq!(t.messages.len(), 1);
        assert_eq!(t.updated_at, 0, "unknown time, not a dropped turn");
    }
}

/// Imports every session Claude Code has on this machine.
///
/// Separate from [`import_all`] so the path lookup stays testable without
/// depending on a home directory.
pub fn import_from_home(threads: &mut Vec<AgentThread>) -> ImportReport {
    match default_root() {
        Some(root) => import_all(&root, threads),
        None => ImportReport::default(),
    }
}
