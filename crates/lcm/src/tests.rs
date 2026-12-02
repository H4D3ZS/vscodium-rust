use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use crate::{Error, Store, StoredMessage, REF_PREFIX};

static COUNTER: AtomicU32 = AtomicU32::new(0);

/// Temp-file db that cleans up after itself.
struct TempDb(PathBuf);

impl TempDb {
    fn new() -> Self {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("lcm-test-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    fn store(&self) -> Store {
        Store::open(self.0.join("lcm.db")).unwrap()
    }
}

impl Drop for TempDb {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn msg(role: &str, content: &str) -> StoredMessage {
    StoredMessage::new(role, content)
}

#[test]
fn append_grep_roundtrip() {
    let t = TempDb::new();
    let s = t.store();
    let id = s.append(msg("user", "scan the target for open redirect bugs")).unwrap();
    s.append(msg("assistant", "writing a fibonacci test")).unwrap();

    let hits = s.grep("redirect", 10).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].id, id);
    assert_eq!(hits[0].role, "user");
    assert!(hits[0].snippet.contains("[redirect]"), "snippet: {}", hits[0].snippet);
    assert!(hits[0].created_at > 0);
    assert!(s.grep("nonexistentterm", 10).unwrap().is_empty());
}

#[test]
fn grep_searches_tool_fields_and_survives_special_chars() {
    let t = TempDb::new();
    let s = t.store();
    let m = msg("tool", "ran command").with_tool(
        "nmap",
        Some("-sV 10.0.0.5".into()),
        Some("22/tcp open ssh OpenSSH 9.6".into()),
    );
    let id = s.append(m).unwrap();
    assert_eq!(s.grep("OpenSSH", 5).unwrap()[0].id, id);
    assert_eq!(s.grep("nmap", 5).unwrap()[0].id, id);
    // FTS syntax characters must not error.
    for q in ["\"unbalanced", "a AND", "foo-bar", "col:val", "(", "*", ""] {
        s.grep(q, 5).unwrap();
    }
    assert!(s.grep("OpenSSH", 0).unwrap().is_empty());
}

#[test]
fn grep_respects_limit_and_requires_all_terms() {
    let t = TempDb::new();
    let s = t.store();
    for i in 0..5 {
        s.append(msg("user", &format!("alpha beta item {i}"))).unwrap();
    }
    s.append(msg("user", "alpha only")).unwrap();
    assert_eq!(s.grep("alpha", 3).unwrap().len(), 3);
    assert_eq!(s.grep("alpha beta", 10).unwrap().len(), 5);
}

#[test]
fn recall_by_id_and_range() {
    let t = TempDb::new();
    let s = t.store();
    let ids: Vec<i64> = (0..5)
        .map(|i| s.append(msg("user", &format!("message {i}"))).unwrap())
        .collect();

    let one = s.recall(ids[2]).unwrap().unwrap();
    assert_eq!(one.id, ids[2]);
    assert_eq!(one.content, "message 2");
    assert!(s.recall(9999).unwrap().is_none());

    let range = s.recall_range(ids[1], ids[3]).unwrap();
    let contents: Vec<_> = range.iter().map(|m| m.content.as_str()).collect();
    assert_eq!(contents, ["message 1", "message 2", "message 3"]);
    assert!(s.recall_range(100, 200).unwrap().is_empty());
}

#[test]
fn storage_is_lossless_including_tool_fields() {
    let t = TempDb::new();
    let s = t.store();
    let big = "x\n\"quoted\" 'single' ünïcode 日本語\t".repeat(500);
    let m = msg("tool", &big).with_tool("sh", Some("{\"a\":1}".into()), Some(big.clone()));
    let id = s.append(m).unwrap();
    let back = s.recall(id).unwrap().unwrap();
    assert_eq!(back.content, big);
    assert_eq!(back.tool_name.as_deref(), Some("sh"));
    assert_eq!(back.tool_args.as_deref(), Some("{\"a\":1}"));
    assert_eq!(back.tool_output.as_deref(), Some(big.as_str()));
    assert!(back.token_est > 0);
}

#[test]
fn persists_across_reopen() {
    let t = TempDb::new();
    let id = t.store().append(msg("user", "durable fact")).unwrap();
    let s = t.store();
    assert_eq!(s.recall(id).unwrap().unwrap().content, "durable fact");
    assert_eq!(s.grep("durable", 5).unwrap().len(), 1);
}

#[test]
fn externalize_expand_roundtrip() {
    let t = TempDb::new();
    let s = t.store();
    let blob = "line of tool output\n".repeat(10_000);
    let r = s.externalize(&blob).unwrap();
    assert!(r.starts_with(REF_PREFIX));
    assert!(r.len() < 64, "reference must be short: {r}");
    assert_eq!(s.externalize(&blob).unwrap(), r, "stable per content");
    assert_ne!(s.externalize("different").unwrap(), r);
    assert_eq!(s.expand(&r).unwrap().as_deref(), Some(blob.as_str()));
    assert_eq!(s.expand(&format!("{REF_PREFIX}deadbeef")).unwrap(), None);
    assert!(matches!(s.expand("http://nope"), Err(Error::InvalidReference(_))));
    assert!(matches!(s.expand("lcm://not hex!"), Err(Error::InvalidReference(_))));
}

#[test]
fn status_counts() {
    let t = TempDb::new();
    let s = t.store();
    let empty = s.status().unwrap();
    assert_eq!((empty.message_count, empty.total_tokens), (0, 0));
    assert!(empty.db_bytes > 0);

    let mut m1 = msg("user", "hello");
    m1.token_est = 10;
    s.append(m1).unwrap();
    let mut m2 = msg("assistant", "world");
    m2.token_est = 15;
    s.append(m2).unwrap();
    let st = s.status().unwrap();
    assert_eq!(st.message_count, 2);
    assert_eq!(st.total_tokens, 25);
}

#[test]
fn token_est_defaults_to_estimate() {
    let t = TempDb::new();
    let s = t.store();
    let id = s.append(msg("user", &"a".repeat(40))).unwrap();
    assert_eq!(s.recall(id).unwrap().unwrap().token_est, 10);
}

#[test]
fn bounded_context_respects_budget() {
    let t = TempDb::new();
    let s = t.store();
    for i in 0..10 {
        let mut m = msg("user", &format!("m{i}"));
        m.token_est = 10;
        s.append(m).unwrap();
    }
    let ctx = s.bounded_context(35).unwrap();
    assert_eq!(ctx.len(), 3);
    assert_eq!(ctx[0].content, "m9", "newest first");
    assert_eq!(ctx[2].content, "m7");
    assert!(ctx.iter().map(|m| m.token_est).sum::<usize>() <= 35);

    assert_eq!(s.bounded_context(30).unwrap().len(), 3);
    assert_eq!(s.bounded_context(9).unwrap().len(), 0);
    assert_eq!(s.bounded_context(10_000).unwrap().len(), 10);
}

#[test]
fn bounded_context_stops_at_first_overflow() {
    let t = TempDb::new();
    let s = t.store();
    for (c, tok) in [("small-old", 1), ("huge", 1000), ("small-new", 1)] {
        let mut m = msg("user", c);
        m.token_est = tok;
        s.append(m).unwrap();
    }
    // The huge message blocks older ones: no gaps in recency.
    let ctx = s.bounded_context(50).unwrap();
    assert_eq!(ctx.len(), 1);
    assert_eq!(ctx[0].content, "small-new");
}

#[test]
fn in_memory_store_works() {
    let s = Store::open_in_memory().unwrap();
    s.append(msg("user", "ephemeral")).unwrap();
    assert_eq!(s.grep("ephemeral", 1).unwrap().len(), 1);
}
