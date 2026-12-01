//! Trajectory rows: building them from a transcript, filtering, and the cache
//! that keeps a streaming turn off the 16ms rebuild path.
//!
//! Moved out of `panels/trajectory.rs`, which keeps the icons and rendering.
//! See the parent module for why.

use super::agent::ChatMessage;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    Prompt,
    Thought,
    Step,
    Tool,
    Response,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowStatus {
    Ok,
    Running,
    Failed,
    /// Neutral: prompts and responses are neither.
    Plain,
}

#[derive(Clone, Debug)]
pub struct TrajectoryRow {
    pub kind: RowKind,
    pub status: RowStatus,
    /// Message index in the transcript, so a row can point back at the turn.
    pub message_idx: usize,
    pub title: String,
    /// Tool arguments, or the body of a prompt/response — expandable.
    pub detail: Option<String>,
    pub duration_ms: Option<u64>,
}

/// Flatten a transcript into the execution timeline, oldest first.
pub fn build_rows(messages: &[ChatMessage]) -> Vec<TrajectoryRow> {
    let mut rows = Vec::new();
    for (idx, msg) in messages.iter().enumerate() {
        if msg.is_user {
            rows.push(TrajectoryRow {
                kind: RowKind::Prompt,
                status: RowStatus::Plain,
                message_idx: idx,
                title: first_line(&msg.text, 80),
                detail: (msg.text.lines().count() > 1).then(|| msg.text.clone()),
                duration_ms: None,
            });
            continue;
        }

        if let Some(thoughts) = msg.thoughts.as_ref().filter(|t| !t.trim().is_empty()) {
            rows.push(TrajectoryRow {
                kind: RowKind::Thought,
                status: RowStatus::Plain,
                message_idx: idx,
                title: "Reasoning".to_string(),
                detail: Some(thoughts.clone()),
                duration_ms: msg.thought_duration_ms,
            });
        }

        for step in &msg.steps {
            rows.push(TrajectoryRow {
                kind: RowKind::Step,
                status: match step.status.as_str() {
                    "completed" => RowStatus::Ok,
                    "failed" => RowStatus::Failed,
                    _ => RowStatus::Running,
                },
                message_idx: idx,
                title: step.label.clone(),
                detail: None,
                duration_ms: step.duration_ms,
            });
        }

        for tc in &msg.tool_calls {
            // A tool that reported an error is a failure even when it ran to
            // completion — that is the row someone is hunting for.
            let failed = tc
                .output
                .as_deref()
                .map(output_looks_like_failure)
                .unwrap_or(false);
            rows.push(TrajectoryRow {
                kind: RowKind::Tool,
                status: if failed {
                    RowStatus::Failed
                } else if tc.completed {
                    RowStatus::Ok
                } else {
                    RowStatus::Running
                },
                message_idx: idx,
                title: tc.name.clone(),
                detail: Some(match (&tc.args, &tc.output) {
                    (args, Some(out)) if !args.is_empty() => format!("{args}\n\n→ {out}"),
                    (args, None) if !args.is_empty() => args.clone(),
                    (_, Some(out)) => out.clone(),
                    _ => String::new(),
                })
                .filter(|d| !d.is_empty()),
                duration_ms: tc.duration_ms,
            });
        }

        if !msg.text.trim().is_empty() {
            rows.push(TrajectoryRow {
                kind: RowKind::Response,
                status: RowStatus::Plain,
                message_idx: idx,
                title: first_line(&msg.text, 80),
                detail: (msg.text.lines().count() > 1).then(|| msg.text.clone()),
                duration_ms: None,
            });
        }
    }
    rows
}

/// Case-insensitive substring over title and detail, plus the failures switch.
pub fn filter_rows<'a>(
    rows: &'a [TrajectoryRow],
    query: &str,
    failures_only: bool,
) -> Vec<(usize, &'a TrajectoryRow)> {
    let needle = query.trim().to_lowercase();
    rows.iter()
        .enumerate()
        .filter(|(_, r)| !failures_only || r.status == RowStatus::Failed)
        .filter(|(_, r)| {
            needle.is_empty()
                || r.title.to_lowercase().contains(&needle)
                || r.detail
                    .as_deref()
                    .map(|d| d.to_lowercase().contains(&needle))
                    .unwrap_or(false)
        })
        .collect()
}

/// Tool transports report failure in the payload, not out of band — the engine
/// hands back `{"status":"denied"}` or an `error` field rather than erroring.
pub fn output_looks_like_failure(output: &str) -> bool {
    let head: String = output.chars().take(400).collect::<String>().to_lowercase();
    ["\"error\"", "'error'", "status\": \"denied", "status\":\"denied", "error:", "failed:"]
        .iter()
        .any(|m| head.contains(m))
}

pub fn first_line(text: &str, max: usize) -> String {
    let line = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
    if line.chars().count() > max {
        format!("{}…", line.chars().take(max).collect::<String>())
    } else {
        line.to_string()
    }
}

pub fn kind_label(kind: RowKind) -> &'static str {
    match kind {
        RowKind::Prompt => "PROMPT",
        RowKind::Thought => "THINK",
        RowKind::Step => "STEP",
        RowKind::Tool => "TOOL",
        RowKind::Response => "REPLY",
    }
}

pub fn format_duration(ms: u64) -> String {
    if ms >= 60_000 {
        format!("{}m{}s", ms / 60_000, (ms % 60_000) / 1000)
    } else if ms >= 1_000 {
        format!("{:.1}s", ms as f64 / 1000.0)
    } else {
        format!("{ms}ms")
    }
}


/// Cache for [`build_rows`].
///
/// The panel re-renders at 16ms while a turn streams, and rebuilding the whole
/// timeline each frame is O(messages × tool calls) of allocation for a result
/// that only changes when the transcript does. Keyed on a cheap fingerprint of
/// the transcript rather than its contents.
pub fn rows_cached(messages: &[ChatMessage]) -> Vec<TrajectoryRow> {
    type Key = (usize, usize, usize, usize);
    static CACHE: std::sync::OnceLock<std::sync::Mutex<Option<(Key, Vec<TrajectoryRow>)>>> =
        std::sync::OnceLock::new();

    // Message count, plus the shape of the last message: its text length, tool
    // count and step count. Those are exactly what grows while a turn streams.
    let last = messages.last();
    let key: Key = (
        messages.len(),
        last.map(|m| m.text.len()).unwrap_or(0),
        last.map(|m| m.tool_calls.len()).unwrap_or(0),
        last.map(|m| m.steps.len()).unwrap_or(0),
    );

    let cache = CACHE.get_or_init(|| std::sync::Mutex::new(None));
    if let Ok(guard) = cache.lock() {
        if let Some((cached_key, rows)) = guard.as_ref() {
            if *cached_key == key {
                return rows.clone();
            }
        }
    }
    let rows = build_rows(messages);
    if let Ok(mut guard) = cache.lock() {
        *guard = Some((key, rows.clone()));
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::shell::agent::{AgentStep, ChatToolCall};

    fn assistant(text: &str) -> ChatMessage {
        let mut m = ChatMessage::user(text);
        m.is_user = false;
        m.role = crate::domain::shell::agent::MessageRole::Assistant;
        m
    }

    #[test]
    fn builds_a_row_per_execution_event() {
        let mut turn = assistant("Done — renamed the function.");
        turn.thoughts = Some("I should grep first".into());
        turn.thought_duration_ms = Some(1200);
        turn.steps = vec![AgentStep {
            label: "Locate callers".into(),
            status: "completed".into(),
            duration_ms: Some(40),
        }];
        turn.tool_calls = vec![
            ChatToolCall {
                name: "grep".into(),
                args: "{\"pattern\":\"foo\"}".into(),
                output: Some("3 matches".into()),
                completed: true,
                duration_ms: Some(80),
            },
            ChatToolCall {
                name: "shell".into(),
                args: "{\"cmd\":\"rm -rf /\"}".into(),
                output: Some("{\"status\":\"denied\"}".into()),
                completed: true,
                duration_ms: None,
            },
        ];

        let rows = build_rows(&[ChatMessage::user("rename it"), turn]);
        let kinds: Vec<RowKind> = rows.iter().map(|r| r.kind).collect();
        assert_eq!(
            kinds,
            vec![
                RowKind::Prompt,
                RowKind::Thought,
                RowKind::Step,
                RowKind::Tool,
                RowKind::Tool,
                RowKind::Response
            ]
        );

        // A denied tool is a failure even though it "completed".
        let denied = rows.iter().find(|r| r.title == "shell").unwrap();
        assert_eq!(denied.status, RowStatus::Failed);
        let ok = rows.iter().find(|r| r.title == "grep").unwrap();
        assert_eq!(ok.status, RowStatus::Ok);
        // Arguments and output both reachable from the one row.
        assert!(ok.detail.as_ref().unwrap().contains("pattern"));
        assert!(ok.detail.as_ref().unwrap().contains("3 matches"));
    }

    #[test]
    fn running_steps_and_tools_are_distinct_from_done() {
        let mut turn = assistant("");
        turn.steps = vec![AgentStep {
            label: "Indexing".into(),
            status: "running".into(),
            duration_ms: None,
        }];
        turn.tool_calls = vec![ChatToolCall {
            name: "read_file".into(),
            args: String::new(),
            output: None,
            completed: false,
            duration_ms: None,
        }];
        let rows = build_rows(&[turn]);
        assert!(rows.iter().all(|r| r.status == RowStatus::Running));
        // An empty assistant message contributes no reply row.
        assert!(rows.iter().all(|r| r.kind != RowKind::Response));
    }

    #[test]
    fn filter_matches_title_and_detail_and_failures_switch() {
        let mut turn = assistant("all good");
        turn.tool_calls = vec![
            ChatToolCall {
                name: "grep".into(),
                args: "{\"pattern\":\"needle\"}".into(),
                output: Some("ok".into()),
                completed: true,
                duration_ms: None,
            },
            ChatToolCall {
                name: "write_file".into(),
                args: String::new(),
                output: Some("error: permission".into()),
                completed: true,
                duration_ms: None,
            },
        ];
        let rows = build_rows(&[turn]);

        // Title match.
        assert_eq!(filter_rows(&rows, "grep", false).len(), 1);
        // Detail match, case-insensitive.
        assert_eq!(filter_rows(&rows, "NEEDLE", false).len(), 1);
        // Everything when the query is blank.
        assert_eq!(filter_rows(&rows, "   ", false).len(), rows.len());
        // Failures switch, and it composes with the query.
        assert_eq!(filter_rows(&rows, "", true).len(), 1);
        assert_eq!(filter_rows(&rows, "grep", true).len(), 0);
    }

    #[test]
    fn the_row_cache_tracks_a_streaming_turn() {
        let mut turn = assistant("partial");
        let first = rows_cached(&[ChatMessage::user("go"), turn.clone()]);

        // Same transcript: same rows (served from the cache).
        let again = rows_cached(&[ChatMessage::user("go"), turn.clone()]);
        assert_eq!(first.len(), again.len());

        // Text grew — the cache must not serve the stale timeline.
        turn.text = "partial answer, now longer".into();
        let grown = rows_cached(&[ChatMessage::user("go"), turn.clone()]);
        assert_eq!(grown.last().unwrap().kind, RowKind::Response);
        assert_ne!(grown.last().unwrap().title, first.last().unwrap().title);

        // A new tool call appears mid-turn.
        turn.tool_calls.push(ChatToolCall {
            name: "grep".into(),
            args: String::new(),
            output: None,
            completed: false,
            duration_ms: None,
        });
        let with_tool = rows_cached(&[ChatMessage::user("go"), turn]);
        assert!(with_tool.iter().any(|r| r.kind == RowKind::Tool));
    }

    #[test]
    fn durations_read_as_time() {
        assert_eq!(format_duration(800), "800ms");
        assert_eq!(format_duration(1500), "1.5s");
        assert_eq!(format_duration(65_000), "1m5s");
    }
}
