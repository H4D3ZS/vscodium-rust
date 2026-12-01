//! Search across every past conversation, not just the thread list.
//!
//! `chat_store` persists threads and the sidebar shows their titles, which is
//! enough to *resume* work and useless for *finding* it: the thing you remember
//! is a phrase from the middle of a conversation three weeks ago, not what the
//! auto-titler called it. Upstream solves that with a task index; this is the
//! local equivalent, built over the threads already on disk rather than a
//! second store that can fall out of sync.
//!
//! Everything here is pure — it takes threads and returns matches — so the
//! ranking rules are covered by tests instead of being discovered in the UI.

use serde::Serialize;

use super::agent::AgentThread;

/// One hit, with enough context to decide whether it is the one you meant.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TaskHit {
    pub thread_id: String,
    pub title: String,
    pub updated_at: i64,
    pub message_count: usize,
    pub pinned: bool,
    pub archived: bool,
    pub workspace: Option<String>,
    /// Text around the first match, or the opening of the conversation when the
    /// query matched the title alone.
    pub snippet: String,
    /// Higher is better. See [`Scope`] for what feeds it.
    pub score: i64,
}

/// What to search, and what to leave out.
#[derive(Clone, Debug, Default)]
pub struct Query {
    pub text: String,
    /// Restrict to one workspace. The sidebar scopes to the open project; search
    /// usually should not, because the thing you are looking for is often from
    /// another checkout.
    pub workspace: Option<String>,
    /// Archived threads are off the main list but still on disk, and are
    /// exactly where an old conversation ends up.
    pub include_archived: bool,
    /// Unix seconds; inclusive bounds.
    pub since: Option<i64>,
    pub until: Option<i64>,
    pub limit: usize,
}

/// Scoring weights, named so the ranking is readable rather than a pile of
/// magic numbers.
mod score {
    /// A title match is what the user remembers most reliably.
    pub const TITLE: i64 = 100;
    /// Their own words beat the assistant's: you remember what you asked.
    pub const USER_MESSAGE: i64 = 20;
    pub const ASSISTANT_MESSAGE: i64 = 8;
    /// A tool call that mentions the term — a file path, a command.
    pub const TOOL: i64 = 12;
    /// Pinned threads were marked as mattering.
    pub const PINNED: i64 = 40;
    /// Archived ones were explicitly set aside.
    pub const ARCHIVED: i64 = -30;
    /// Each additional match in the same thread, with diminishing returns so a
    /// long thread that says the word twenty times does not bury a short one
    /// that is actually about it.
    pub const REPEAT: i64 = 3;
    pub const MAX_REPEATS: i64 = 10;
    /// Ceiling on everything the body contributes.
    ///
    /// Without it, relevance is just length: a 40-message thread that mentions
    /// the term in passing accumulates more than a short thread whose *title*
    /// is the term. Capping below [`TITLE`] keeps "this conversation is about
    /// X" ahead of "X came up a lot in this conversation".
    pub const MAX_BODY: i64 = 60;
}

/// Characters of context on each side of a match.
const SNIPPET_PAD: usize = 60;

/// Text around the first occurrence, on char boundaries.
///
/// Slicing bytes here would panic on any conversation containing non-ASCII —
/// which is most of them, as soon as someone pastes a path with an accent or a
/// model emits an em dash.
pub fn snippet_around(haystack: &str, needle_lower: &str) -> Option<String> {
    let lower = haystack.to_lowercase();
    let at = lower.find(needle_lower)?;
    // Byte offsets from the lowercased copy can differ from the original when
    // lowercasing changes a character's length, so walk the original by chars.
    let char_at = lower[..at].chars().count();
    let chars: Vec<char> = haystack.chars().collect();
    let start = char_at.saturating_sub(SNIPPET_PAD);
    let end = (char_at + needle_lower.chars().count() + SNIPPET_PAD).min(chars.len());

    let mut out = String::new();
    if start > 0 {
        out.push('…');
    }
    out.extend(chars[start..end].iter());
    if end < chars.len() {
        out.push('…');
    }
    // Collapse whitespace: a snippet spanning a code block is unreadable as a
    // single line otherwise.
    Some(out.split_whitespace().collect::<Vec<_>>().join(" "))
}

fn first_words(text: &str, n: usize) -> String {
    let words: Vec<&str> = text.split_whitespace().take(n).collect();
    let mut s = words.join(" ");
    if !s.is_empty() && text.split_whitespace().count() > n {
        s.push('…');
    }
    s
}

/// Search the threads. An empty query lists them by recency, which is what an
/// opened-but-not-yet-typed-in search box should show.
pub fn search(threads: &[AgentThread], q: &Query) -> Vec<TaskHit> {
    let needle = q.text.trim().to_lowercase();
    let limit = if q.limit == 0 { 50 } else { q.limit };
    let mut hits: Vec<TaskHit> = Vec::new();

    for t in threads {
        if t.archived && !q.include_archived {
            continue;
        }
        if let Some(ws) = &q.workspace {
            let same = t
                .workspace
                .as_ref()
                .map(|p| p.to_string_lossy() == ws.as_str())
                .unwrap_or(false);
            if !same {
                continue;
            }
        }
        if q.since.is_some_and(|s| t.updated_at < s) {
            continue;
        }
        if q.until.is_some_and(|u| t.updated_at > u) {
            continue;
        }

        let mut s = 0i64;
        let mut body = 0i64;
        let mut matches = 0i64;
        let mut snippet: Option<String> = None;

        if needle.is_empty() {
            // Listing mode: no text to score, so recency does the ordering.
            s = 1;
        } else {
            if t.title.to_lowercase().contains(&needle) {
                s += score::TITLE;
                matches += 1;
            }
            for m in &t.messages {
                if m.text.to_lowercase().contains(&needle) {
                    body += if m.is_user {
                        score::USER_MESSAGE
                    } else {
                        score::ASSISTANT_MESSAGE
                    };
                    matches += 1;
                    if snippet.is_none() {
                        snippet = snippet_around(&m.text, &needle);
                    }
                }
                for tc in &m.tool_calls {
                    // A tool call carries the file paths and commands a user is
                    // most likely to search for.
                    let hay = format!("{} {}", tc.name, tc.args);
                    if hay.to_lowercase().contains(&needle) {
                        body += score::TOOL;
                        matches += 1;
                        if snippet.is_none() {
                            snippet = snippet_around(&hay, &needle);
                        }
                    }
                }
            }
            if matches == 0 {
                continue;
            }
            s += body.min(score::MAX_BODY);
            s += score::REPEAT * (matches - 1).min(score::MAX_REPEATS);
        }

        if t.pinned {
            s += score::PINNED;
        }
        if t.archived {
            s += score::ARCHIVED;
        }

        hits.push(TaskHit {
            thread_id: t.id.clone(),
            title: t.title.clone(),
            updated_at: t.updated_at,
            message_count: t.messages.len(),
            pinned: t.pinned,
            archived: t.archived,
            workspace: t.workspace.as_ref().map(|p| p.to_string_lossy().into_owned()),
            snippet: snippet.unwrap_or_else(|| {
                t.messages
                    .first()
                    .map(|m| first_words(&m.text, 14))
                    .unwrap_or_default()
            }),
            score: s,
        });
    }

    // Score first, then recency: two equally relevant threads should come back
    // newest-first, and the order must be total so results do not shuffle
    // between identical searches.
    hits.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then(b.updated_at.cmp(&a.updated_at))
            .then(a.thread_id.cmp(&b.thread_id))
    });
    hits.truncate(limit);
    hits
}

/// Every workspace that has conversations, with how many — for a filter list.
pub fn workspaces(threads: &[AgentThread]) -> Vec<(String, usize)> {
    let mut counts: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    for t in threads {
        if let Some(ws) = &t.workspace {
            *counts
                .entry(ws.to_string_lossy().into_owned())
                .or_default() += 1;
        }
    }
    let mut out: Vec<(String, usize)> = counts.into_iter().collect();
    // Busiest first: that is the project you are most likely filtering to.
    out.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::shell::agent::{ChatMessage, ChatToolCall};

    fn thread(id: &str, title: &str, updated_at: i64, msgs: Vec<ChatMessage>) -> AgentThread {
        AgentThread {
            id: id.into(),
            title: title.into(),
            created_at: String::new(),
            messages: msgs,
            updated_at,
            pinned: false,
            archived: false,
            workspace: None,
        }
    }

    fn user(text: &str) -> ChatMessage {
        ChatMessage::user(text)
    }

    fn assistant(text: &str) -> ChatMessage {
        let mut m = ChatMessage::user(text);
        m.is_user = false;
        m
    }

    #[test]
    fn finds_a_phrase_from_the_middle_of_a_conversation() {
        // The whole point: the title says nothing about the thing you remember.
        let threads = vec![thread(
            "t1",
            "Untitled",
            100,
            vec![
                user("hello"),
                assistant("I changed the idle timeout in modelStream"),
            ],
        )];
        let hits = search(
            &threads,
            &Query {
                text: "idle timeout".into(),
                ..Default::default()
            },
        );
        assert_eq!(hits.len(), 1);
        assert!(hits[0].snippet.contains("idle timeout"), "{:?}", hits[0].snippet);
    }

    #[test]
    fn a_title_match_outranks_a_body_match_and_the_users_words_outrank_the_models() {
        let threads = vec![
            thread("body-assistant", "Untitled", 100, vec![assistant("about vulkan")]),
            thread("body-user", "Untitled", 100, vec![user("about vulkan")]),
            thread("title", "Vulkan backend", 100, vec![user("unrelated")]),
        ];
        let hits = search(
            &threads,
            &Query {
                text: "vulkan".into(),
                ..Default::default()
            },
        );
        let order: Vec<&str> = hits.iter().map(|h| h.thread_id.as_str()).collect();
        assert_eq!(order, vec!["title", "body-user", "body-assistant"]);
    }

    #[test]
    fn tool_calls_are_searchable_because_that_is_where_paths_live() {
        let mut m = assistant("done");
        m.tool_calls = vec![ChatToolCall {
            name: "view_file".into(),
            args: "{\"path\":\"src/domain/cua/input.rs\"}".into(),
            output: None,
            completed: true,
            duration_ms: None,
        }];
        let threads = vec![thread("t1", "Untitled", 1, vec![m])];
        let hits = search(
            &threads,
            &Query {
                text: "cua/input.rs".into(),
                ..Default::default()
            },
        );
        assert_eq!(hits.len(), 1);
        assert!(hits[0].snippet.contains("input.rs"));
    }

    #[test]
    fn pinned_rises_and_archived_sinks_but_archived_is_still_findable() {
        let mut pinned = thread("pin", "Untitled", 10, vec![user("needle")]);
        pinned.pinned = true;
        let mut archived = thread("arc", "Untitled", 99, vec![user("needle")]);
        archived.archived = true;
        let plain = thread("plain", "Untitled", 50, vec![user("needle")]);
        let threads = vec![archived, plain, pinned];

        // By default an archived thread is out of the way entirely.
        let hits = search(
            &threads,
            &Query {
                text: "needle".into(),
                ..Default::default()
            },
        );
        let ids: Vec<&str> = hits.iter().map(|h| h.thread_id.as_str()).collect();
        assert_eq!(ids, vec!["pin", "plain"]);

        // Asking for it finds it, ranked last — an old conversation set aside
        // is exactly what a search three weeks later is looking for.
        let hits = search(
            &threads,
            &Query {
                text: "needle".into(),
                include_archived: true,
                ..Default::default()
            },
        );
        let ids: Vec<&str> = hits.iter().map(|h| h.thread_id.as_str()).collect();
        assert_eq!(ids, vec!["pin", "plain", "arc"]);
    }

    #[test]
    fn repeat_matches_help_but_cannot_bury_a_short_relevant_thread() {
        let spammy = thread(
            "spam",
            "Untitled",
            1,
            (0..40).map(|_| assistant("cache cache cache")).collect(),
        );
        let on_point = thread("point", "Cache design", 1, vec![user("cache")]);
        let hits = search(
            &[spammy, on_point],
            &Query {
                text: "cache".into(),
                ..Default::default()
            },
        );
        assert_eq!(hits[0].thread_id, "point");
    }

    #[test]
    fn filters_by_workspace_and_date_range() {
        let mut a = thread("a", "A", 100, vec![user("x")]);
        a.workspace = Some("/repo/one".into());
        let mut b = thread("b", "B", 200, vec![user("x")]);
        b.workspace = Some("/repo/two".into());
        let threads = vec![a, b];

        let hits = search(
            &threads,
            &Query {
                text: "x".into(),
                workspace: Some("/repo/two".into()),
                ..Default::default()
            },
        );
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].thread_id, "b");

        let hits = search(
            &threads,
            &Query {
                text: "x".into(),
                since: Some(150),
                ..Default::default()
            },
        );
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].thread_id, "b");

        let hits = search(
            &threads,
            &Query {
                text: "x".into(),
                until: Some(150),
                ..Default::default()
            },
        );
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].thread_id, "a");

        // Inclusive bounds, so a thread exactly on the edge is not lost.
        let hits = search(
            &threads,
            &Query {
                text: "x".into(),
                since: Some(100),
                until: Some(100),
                ..Default::default()
            },
        );
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].thread_id, "a");
    }

    #[test]
    fn an_empty_query_lists_by_recency_and_respects_the_limit() {
        let threads: Vec<AgentThread> = (0..5)
            .map(|i| thread(&format!("t{i}"), "T", i as i64, vec![user("hi")]))
            .collect();
        let hits = search(&threads, &Query::default());
        assert_eq!(hits.len(), 5);
        assert_eq!(hits[0].thread_id, "t4", "newest first");

        let hits = search(
            &threads,
            &Query {
                limit: 2,
                ..Default::default()
            },
        );
        assert_eq!(hits.len(), 2);
    }

    #[test]
    fn search_is_case_insensitive_and_survives_non_ascii() {
        // Byte slicing for the snippet would panic here.
        let threads = vec![thread(
            "t1",
            "Untitled",
            1,
            vec![user("the café — naïve ROUNDTRIP of ünïcode text")],
        )];
        let hits = search(
            &threads,
            &Query {
                text: "roundtrip".into(),
                ..Default::default()
            },
        );
        assert_eq!(hits.len(), 1);
        assert!(hits[0].snippet.to_lowercase().contains("roundtrip"));
    }

    #[test]
    fn a_long_match_is_trimmed_with_ellipses_on_both_sides() {
        let long = format!("{} NEEDLE {}", "a ".repeat(200), "b ".repeat(200));
        let s = snippet_around(&long, "needle").unwrap();
        assert!(s.starts_with('…') && s.ends_with('…'), "{s}");
        assert!(s.contains("NEEDLE"));
        // Whitespace is collapsed, so it reads as one line.
        assert!(!s.contains("  "));
    }

    #[test]
    fn a_miss_is_empty_rather_than_everything() {
        let threads = vec![thread("t1", "Untitled", 1, vec![user("hello")])];
        assert!(search(
            &threads,
            &Query {
                text: "zzzzz".into(),
                ..Default::default()
            }
        )
        .is_empty());
        assert!(snippet_around("hello", "zzz").is_none());
    }

    #[test]
    fn workspaces_are_listed_busiest_first() {
        let mut a = thread("a", "A", 1, vec![]);
        a.workspace = Some("/one".into());
        let mut b = thread("b", "B", 1, vec![]);
        b.workspace = Some("/two".into());
        let mut c = thread("c", "C", 1, vec![]);
        c.workspace = Some("/two".into());
        let d = thread("d", "D", 1, vec![]); // no workspace at all

        let got = workspaces(&[a, b, c, d]);
        assert_eq!(
            got,
            vec![("/two".to_string(), 2), ("/one".to_string(), 1)]
        );
    }
}
