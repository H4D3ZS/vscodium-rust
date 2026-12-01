use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

/// Counter so each test gets a unique tempdir without depending on a uuid crate.
static TEST_DIR_COUNTER: AtomicU64 = AtomicU64::new(0);

pub(super) fn tempdir(label: &str) -> PathBuf {
    let n = TEST_DIR_COUNTER.fetch_add(1, Ordering::SeqCst);
    let pid = std::process::id();
    let dir = std::env::temp_dir().join(format!("kortex_kvcache_test_{}_{}_{}", label, pid, n));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create tempdir");
    dir
}

pub(super) fn test_identity() -> super::super::types::ModelIdentity {
    super::super::types::ModelIdentity {
        model_id: "test-model".into(),
        tokenizer_hash: "test-tok-hash".into(),
        quant_signature: "Q4_K_M".into(),
    }
}

pub(super) fn opts_at(base: &Path, max_bytes: u64) -> KvCacheOptions {
    KvCacheOptions {
        index_dir: base.join("index"),
        slot_dir: base.join("slots"),
        max_bytes,
        min_tokens: 4,
        cold_max_tokens: 1_000,
        boundary_trim_tokens: 0,
        boundary_align_tokens: 4,
        continued_interval_tokens: 100,
        slot_id: 0,
        upstream_url: "http://127.0.0.1:1".into(),
        proxy_host: "127.0.0.1".into(),
        proxy_port: 0,
        model: test_identity(),
        match_policy: super::super::types::ModelMatchPolicy::SameModel,
        tier: super::super::types::CacheTier::Auto,
        engine_harness: None,
        engine_tier2: None,
        engine_kv_anchors: None,
    }
}

/// Synthesize an entry whose slotbin file actually exists on disk so the
/// store doesn't garbage-collect it during reload_index. Entry is stamped
/// with the same identity as the store's `opts` so lookups succeed.
pub(super) fn make_entry(opts: &KvCacheOptions, tokens: &[u32], size_bytes: u64) -> KvCacheEntry {
    let sha = sha256_tokens_hex(tokens);
    let slotbin_path = slotbin_path(opts, &sha);
    // Write a fake slot binary of the requested size.
    let payload = vec![0u8; size_bytes as usize];
    fs::write(&slotbin_path, &payload).unwrap();
    KvCacheEntry {
        sha,
        prefix_token_count: tokens.len() as u32,
        ctx_size: 8192,
        created_at: KvCacheEntry::now_unix(),
        last_used_at: KvCacheEntry::now_unix(),
        hit_count: 0,
        slotbin_path: slotbin_path.to_string_lossy().into_owned(),
        slotbin_size: size_bytes,
        rendered_text: String::new(),
        model: opts.model.clone(),
        save_reason: super::super::types::SaveReason::Cold,
    }
}

#[test]
fn sha256_tokens_is_stable() {
    let a = sha256_tokens_hex(&[1, 2, 3, 4]);
    let b = sha256_tokens_hex(&[1, 2, 3, 4]);
    assert_eq!(a, b);
    assert_eq!(a.len(), 64);
}

#[test]
fn sha256_tokens_changes_with_order() {
    let a = sha256_tokens_hex(&[1, 2, 3]);
    let b = sha256_tokens_hex(&[3, 2, 1]);
    assert_ne!(a, b);
}

#[test]
fn sha256_tokens_empty_input_yields_empty_sha256_digest() {
    // SHA-256 of zero bytes is the well-known constant. Any change here
    // would break compatibility with already-saved entries.
    let a = sha256_tokens_hex(&[]);
    assert_eq!(
        a,
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
}

#[test]
fn align_save_count_respects_boundary() {
    let opts = KvCacheOptions {
        boundary_align_tokens: 1024,
        boundary_trim_tokens: 16,
        min_tokens: 256,
        ..Default::default()
    };
    // 5000 - 16 = 4984 -> aligned down to 4096.
    assert_eq!(align_save_count(&opts, 5000), 4096);
    // 200 -> below min, returns min.
    assert_eq!(align_save_count(&opts, 200), 256);
}

#[test]
fn align_save_count_handles_zero_alignment() {
    let opts = KvCacheOptions {
        boundary_align_tokens: 0,
        boundary_trim_tokens: 5,
        min_tokens: 100,
        ..Default::default()
    };
    // 0 alignment short-circuits to just trimmed value.
    assert_eq!(align_save_count(&opts, 200), 195);
}

// ── CacheStore API ──────────────────────────────────────────────────

#[test]
fn open_creates_directories_when_missing() {
    let base = tempdir("opendir");
    let opts = opts_at(&base, 1 << 20);
    let _ = CacheStore::open(opts.clone()).unwrap();
    assert!(opts.index_dir.exists());
    assert!(opts.slot_dir.exists());
}

#[test]
fn put_then_longest_prefix_returns_the_match() {
    let base = tempdir("put_match");
    let opts = opts_at(&base, 1 << 20);
    let mut store = CacheStore::open(opts.clone()).unwrap();
    let tokens = vec![10u32, 20, 30, 40, 50, 60, 70, 80];
    let entry = make_entry(&opts, &tokens, 1024);
    let expected_sha = entry.sha.clone();
    store.put(entry).unwrap();

    // Asking for the same tokens (or a longer superset) returns the prefix.
    let m = store.longest_prefix(&tokens).expect("hit on exact prefix");
    assert_eq!(m.prefix_token_count, tokens.len() as u32);
    assert_eq!(m.sha, expected_sha);

    let mut longer = tokens.clone();
    longer.extend_from_slice(&[99, 98, 97, 96]);
    let m = store.longest_prefix(&longer).expect("hit on extended");
    assert_eq!(m.prefix_token_count, tokens.len() as u32);
}

#[test]
fn longest_prefix_returns_longest_when_multiple_match() {
    let base = tempdir("multi_match");
    let opts = opts_at(&base, 1 << 20);
    let mut store = CacheStore::open(opts.clone()).unwrap();
    let short = vec![1u32, 2, 3, 4];
    let mid = vec![1u32, 2, 3, 4, 5, 6, 7, 8];
    let mut full = mid.clone();
    full.extend_from_slice(&[9, 10, 11, 12]);
    store.put(make_entry(&opts, &short, 64)).unwrap();
    store.put(make_entry(&opts, &mid, 128)).unwrap();
    store.put(make_entry(&opts, &full, 256)).unwrap();

    let m = store.longest_prefix(&full).expect("must hit");
    assert_eq!(m.prefix_token_count, full.len() as u32);

    // Asking for tokens that only have the short and mid prefixes available
    // should give us the mid one.
    let mut alt = mid.clone();
    alt.extend_from_slice(&[100, 101, 102, 103]); // diverges after mid
    let m = store.longest_prefix(&alt).expect("must hit");
    assert_eq!(m.prefix_token_count, mid.len() as u32);
}

#[test]
fn longest_prefix_returns_none_for_short_input() {
    let base = tempdir("short_input");
    let opts = opts_at(&base, 1 << 20);
    let store = CacheStore::open(opts).unwrap();
    // Below min_tokens (4 in our test config) — never even searches.
    assert!(store.longest_prefix(&[1, 2]).is_none());
}

#[test]
fn longest_prefix_misses_when_tokens_diverge_immediately() {
    let base = tempdir("diverge");
    let opts = opts_at(&base, 1 << 20);
    let mut store = CacheStore::open(opts.clone()).unwrap();
    store.put(make_entry(&opts, &[1, 2, 3, 4, 5], 64)).unwrap();
    // Different tokens, same length → different SHA → no match.
    assert!(store.longest_prefix(&[9, 9, 9, 9, 9]).is_none());
}

#[test]
fn touch_increments_hit_count_and_persists() {
    let base = tempdir("touch");
    let opts = opts_at(&base, 1 << 20);
    let mut store = CacheStore::open(opts.clone()).unwrap();
    let tokens = vec![1u32, 2, 3, 4, 5, 6];
    let entry = make_entry(&opts, &tokens, 64);
    let sha = entry.sha.clone();
    store.put(entry).unwrap();

    store.touch(&sha).unwrap();
    store.touch(&sha).unwrap();

    // Reload from disk; hit_count should have been persisted twice.
    let store2 = CacheStore::open(opts).unwrap();
    let e = store2.entries_iter().find(|e| e.sha == sha).expect("present");
    assert_eq!(e.hit_count, 2);
}

#[test]
fn lru_evicts_oldest_when_budget_exceeded() {
    let base = tempdir("lru");
    // Budget = 800 bytes; two 600-byte entries → put #2 must evict put #1.
    let opts = opts_at(&base, 800);
    let mut store = CacheStore::open(opts.clone()).unwrap();

    let mut a = make_entry(&opts, &[1, 1, 1, 1, 1, 1], 600);
    let mut b = make_entry(&opts, &[2, 2, 2, 2, 2, 2], 600);
    // Hand-set last_used_at so eviction is deterministic.
    a.last_used_at = 1000;
    b.last_used_at = 2000;
    let a_sha = a.sha.clone();
    let b_sha = b.sha.clone();
    let a_slot = a.slotbin_path.clone();

    store.put(a).unwrap();
    store.put(b).unwrap(); // pushes total to 1200 → evicts oldest (a)

    let stats = store.stats();
    assert!(
        stats.total_bytes <= 800,
        "total_bytes ({}) exceeded budget after eviction",
        stats.total_bytes
    );
    assert_eq!(stats.evictions, 1, "exactly one entry should have been evicted");
    assert!(!store.contains(&a_sha), "oldest entry a must be evicted");
    assert!(store.contains(&b_sha), "newer entry b must survive");
    // Eviction must wipe both the index file *and* the slot binary.
    let a_kkv = opts.index_dir.join(format!("{}.kkv", a_sha));
    assert!(!a_kkv.exists(), "stale .kkv must be removed on eviction");
    assert!(!Path::new(&a_slot).exists(), "stale .slotbin must be removed on eviction");
}

#[test]
fn record_miss_and_skipped_tokens_increment_stats() {
    let base = tempdir("stats_inc");
    let opts = opts_at(&base, 1 << 20);
    let mut store = CacheStore::open(opts).unwrap();
    store.record_miss();
    store.record_miss();
    store.record_skipped_tokens(123);
    store.record_skipped_tokens(7);
    let s = store.stats();
    assert_eq!(s.misses, 2);
    assert_eq!(s.tokens_skipped, 130);
}

#[test]
fn reload_index_drops_orphaned_indices() {
    let base = tempdir("orphan");
    let opts = opts_at(&base, 1 << 20);
    let mut store = CacheStore::open(opts.clone()).unwrap();
    let tokens = vec![1u32, 2, 3, 4, 5];
    let entry = make_entry(&opts, &tokens, 64);
    let sha = entry.sha.clone();
    store.put(entry.clone()).unwrap();

    // Orphan it: delete the slotbin file but leave the .kkv index behind.
    fs::remove_file(&entry.slotbin_path).unwrap();

    // Re-open: orphan must be cleaned up.
    let store2 = CacheStore::open(opts.clone()).unwrap();
    assert!(!store2.contains(&sha), "orphaned index should be dropped");
    let kkv = opts.index_dir.join(format!("{}.kkv", sha));
    assert!(!kkv.exists(), "stale .kkv must be removed by reload_index");
}
