//! Chat history on disk.
//!
//! The shell used to hold conversations in memory only, so every restart lost
//! them. This persists threads the way upstream's task list does: one JSON
//! file, newest first, pinned threads never trimmed, and each thread tagged
//! with the workspace it belongs to so the list can be scoped to the project
//! in front of you.
//!
//! Writes are debounced by the caller (see `HadesNativeState::flush_chats_if_due`)
//! because a streaming answer mutates the transcript on every token.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::domain::shell::agent::AgentThread;

/// Unpinned threads beyond this are dropped oldest-first. Generous enough that
/// nobody hits it by working normally, small enough that the file stays a file.
const MAX_THREADS: usize = 200;

#[derive(Serialize, Deserialize, Default)]
pub struct ChatHistory {
    #[serde(default)]
    pub threads: Vec<AgentThread>,
}

pub fn history_path(session_dir: Option<&Path>) -> PathBuf {
    let dir = session_dir
        .map(|d| d.to_path_buf())
        .or_else(|| dirs::home_dir().map(|h| h.join(".vscodium-rust")))
        .unwrap_or_default();
    dir.join("chats.json")
}

pub fn load(path: &Path) -> Vec<AgentThread> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    // A corrupt or half-written file must not take the shell down with it; an
    // empty history is a recoverable state, a panic at startup is not.
    let mut threads = serde_json::from_str::<ChatHistory>(&text)
        .map(|h| h.threads)
        .unwrap_or_default();
    sort(&mut threads);
    threads
}

/// Pinned first, then most recently used. Matches the list order the UI draws.
pub fn sort(threads: &mut [AgentThread]) {
    threads.sort_by(|a, b| {
        b.pinned
            .cmp(&a.pinned)
            .then(b.updated_at.cmp(&a.updated_at))
    });
}

/// Replace the file with `threads`, dropping empty ones and trimming the tail.
///
/// Written to a sibling temp file and renamed, so a crash mid-write leaves the
/// previous history intact rather than a truncated file that loads as empty.
pub fn save(path: &Path, threads: &[AgentThread]) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    let mut keep: Vec<AgentThread> = threads.iter().filter(|t| !t.is_empty()).cloned().collect();
    sort(&mut keep);
    if keep.len() > MAX_THREADS {
        let pinned = keep.iter().filter(|t| t.pinned).count();
        // Never trim a pinned thread, even past the cap.
        keep.truncate(MAX_THREADS.max(pinned));
    }

    // Secrets pasted into a prompt or echoed by a tool must not reach disk.
    let redacted =
        crate::domain::exfil::redaction::redact_serializable(&ChatHistory { threads: keep });
    let Ok(json) = serde_json::to_string(&redacted) else {
        return;
    };
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, json).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

pub fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// "just now" / "14m" / "3h" / "2d" — the age column in the thread list.
pub fn relative_age(updated_at: i64) -> String {
    if updated_at <= 0 {
        return String::new();
    }
    let secs = (now_secs() - updated_at).max(0);
    match secs {
        0..=59 => "just now".to_string(),
        60..=3599 => format!("{}m", secs / 60),
        3600..=86_399 => format!("{}h", secs / 3600),
        _ => format!("{}d", secs / 86_400),
    }
}

/// Render a conversation as Markdown for export or sharing.
///
/// Includes the execution detail, not just the prose: a transcript without its
/// tool calls is not reviewable, which is the only reason to export one.
pub fn to_markdown(thread: &AgentThread) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "# {}\n\n",
        if thread.title.is_empty() {
            "Conversation"
        } else {
            &thread.title
        }
    ));
    if let Some(ws) = thread.workspace.as_ref() {
        out.push_str(&format!("_Workspace: {}_\n\n", ws.display()));
    }

    for msg in &thread.messages {
        out.push_str(if msg.is_user {
            "## You\n\n"
        } else {
            "## Assistant\n\n"
        });
        if let Some(thoughts) = msg.thoughts.as_ref().filter(|t| !t.trim().is_empty()) {
            out.push_str("<details><summary>Reasoning</summary>\n\n");
            out.push_str(thoughts.trim());
            out.push_str("\n\n</details>\n\n");
        }
        if !msg.text.trim().is_empty() {
            out.push_str(msg.text.trim());
            out.push_str("\n\n");
        }
        for tc in &msg.tool_calls {
            out.push_str(&format!("### Tool: `{}`\n\n", tc.name));
            if !tc.args.is_empty() {
                out.push_str("```json\n");
                out.push_str(tc.args.trim());
                out.push_str("\n```\n\n");
            }
            if let Some(output) = tc.output.as_ref().filter(|o| !o.trim().is_empty()) {
                out.push_str("```\n");
                // Tool output can be enormous; the export keeps it bounded.
                out.push_str(output.chars().take(4000).collect::<String>().trim());
                out.push_str("\n```\n\n");
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thread(id: &str, updated_at: i64, pinned: bool, msgs: usize) -> AgentThread {
        AgentThread {
            id: id.to_string(),
            title: id.to_string(),
            updated_at,
            pinned,
            messages: (0..msgs)
                .map(|_| crate::domain::shell::agent::ChatMessage::user("hi"))
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn round_trip_drops_empties_and_keeps_order() {
        let dir = std::env::temp_dir().join(format!("chatstore-{}", now_secs()));
        let path = dir.join("chats.json");

        let threads = vec![
            thread("old", 100, false, 1),
            thread("empty", 999, false, 0),
            thread("new", 500, false, 2),
            thread("pinned-old", 1, true, 1),
        ];
        save(&path, &threads);
        let loaded = load(&path);

        // The never-used conversation is not worth a line in the file.
        assert_eq!(loaded.len(), 3);
        // Pinned first, then most recent.
        assert_eq!(loaded[0].id, "pinned-old");
        assert_eq!(loaded[1].id, "new");
        assert_eq!(loaded[2].id, "old");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_file_loads_as_empty() {
        let dir = std::env::temp_dir().join(format!("chatstore-bad-{}", now_secs()));
        let path = dir.join("chats.json");
        let _ = std::fs::create_dir_all(&dir);
        std::fs::write(&path, "{not json").unwrap();
        assert!(load(&path).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn markdown_export_carries_prose_and_tool_calls() {
        let mut t = thread("t", 1, false, 0);
        t.title = "Fix the capture loop".into();
        let mut user = crate::domain::shell::agent::ChatMessage::user("why is it slow?");
        user.is_user = true;
        let mut reply = crate::domain::shell::agent::ChatMessage::user("Because of the encode.");
        reply.is_user = false;
        reply.thoughts = Some("check the profiler".into());
        reply.tool_calls = vec![crate::domain::shell::agent::ChatToolCall {
            name: "read_file".into(),
            args: "{\"path\":\"a.rs\"}".into(),
            output: Some("fn main() {}".into()),
            completed: true,
            duration_ms: Some(12),
        }];
        t.messages = vec![user, reply];

        let md = to_markdown(&t);
        assert!(md.starts_with("# Fix the capture loop"));
        assert!(md.contains("## You"));
        assert!(md.contains("why is it slow?"));
        assert!(md.contains("## Assistant"));
        // Reasoning is collapsed, not dropped.
        assert!(md.contains("<details><summary>Reasoning</summary>"));
        assert!(md.contains("check the profiler"));
        // The tool call and both halves of it survive.
        assert!(md.contains("### Tool: `read_file`"));
        assert!(md.contains("\"path\":\"a.rs\""));
        assert!(md.contains("fn main() {}"));
    }

    #[test]
    fn titles_come_from_the_first_user_message() {
        let mut t = thread("t", 1, false, 0);
        t.title = "New Conversation 3".into();
        t.messages = thread("x", 1, false, 1).messages;
        t.messages[0].text = "Explain the capture loop\nsecond line".into();
        t.retitle_from_first_message();
        assert_eq!(t.title, "Explain the capture loop");

        // A title the user set is left alone.
        let mut named = t.clone();
        named.title = "My thread".into();
        named.retitle_from_first_message();
        assert_eq!(named.title, "My thread");
    }
}
