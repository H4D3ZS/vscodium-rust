//! Index-file, tmp-file and slot round-trip tests for the store.

use super::tests::{make_entry, opts_at, tempdir};
use super::*;

#[test]
fn write_then_read_index_file_roundtrips() {
    let base = tempdir("roundtrip");
    let opts = opts_at(&base, 1 << 20);
    let _ = CacheStore::open(opts.clone()).unwrap();
    let entry = make_entry(&opts, &[7, 7, 7, 7, 7], 32);
    let path = opts.index_dir.join(format!("{}.kkv", entry.sha));
    write_index_file(&path, &entry).unwrap();
    let read_back = read_index_file(&path).unwrap();
    assert_eq!(read_back.sha, entry.sha);
    assert_eq!(read_back.prefix_token_count, entry.prefix_token_count);
    assert_eq!(read_back.slotbin_path, entry.slotbin_path);
}

#[test]
fn read_index_file_rejects_bad_magic() {
    let base = tempdir("badmagic");
    let opts = opts_at(&base, 1 << 20);
    let _ = CacheStore::open(opts.clone()).unwrap();
    let path = opts.index_dir.join("garbage.kkv");
    // First 4 bytes != "KKVI" → must be rejected.
    fs::write(&path, b"NOPEXXXXjsonhere").unwrap();
    assert!(read_index_file(&path).is_err());
}

// ── ds4-shaped behaviour ────────────────────────────────────────────

#[test]
fn longest_prefix_rejects_entries_from_other_models() {
    use super::super::types::ModelIdentity;
    let base = tempdir("model_iso");
    let opts = opts_at(&base, 1 << 20);
    let mut store = CacheStore::open(opts.clone()).unwrap();
    let tokens = vec![1u32, 2, 3, 4, 5, 6, 7, 8];

    // Insert an entry stamped with a *different* model identity.
    let mut foreign = make_entry(&opts, &tokens, 64);
    foreign.model = ModelIdentity {
        model_id: "completely-different-model".into(),
        tokenizer_hash: "different-tok".into(),
        quant_signature: "Q4_K_M".into(),
    };
    store.put(foreign).unwrap();

    // Default policy = SameModel → must reject.
    assert!(
        store.longest_prefix(&tokens).is_none(),
        "must not return entries from a different model"
    );
}

#[test]
fn longest_prefix_accepts_same_model_different_quant() {
    use super::super::types::ModelIdentity;
    let base = tempdir("same_model_diff_quant");
    let opts = opts_at(&base, 1 << 20);
    let mut store = CacheStore::open(opts.clone()).unwrap();
    let tokens = vec![1u32, 2, 3, 4, 5, 6, 7, 8];

    // Same model + tokenizer, different routed-expert quant. SameModel
    // policy (default) must still accept this.
    let mut e = make_entry(&opts, &tokens, 64);
    e.model = ModelIdentity {
        model_id: opts.model.model_id.clone(),
        tokenizer_hash: opts.model.tokenizer_hash.clone(),
        quant_signature: "IQ2_XXS".into(),
    };
    store.put(e).unwrap();

    let hit = store.longest_prefix(&tokens).expect("must accept same-model entry");
    assert_eq!(hit.prefix_token_count, tokens.len() as u32);
}

#[test]
fn longest_prefix_strict_policy_rejects_different_quant() {
    use super::super::types::{ModelIdentity, ModelMatchPolicy};
    let base = tempdir("strict_quant");
    let mut opts = opts_at(&base, 1 << 20);
    opts.match_policy = ModelMatchPolicy::Strict;
    let mut store = CacheStore::open(opts.clone()).unwrap();
    let tokens = vec![1u32, 2, 3, 4, 5, 6, 7, 8];

    let mut e = make_entry(&opts, &tokens, 64);
    e.model = ModelIdentity {
        model_id: opts.model.model_id.clone(),
        tokenizer_hash: opts.model.tokenizer_hash.clone(),
        quant_signature: "DIFFERENT".into(),
    };
    store.put(e).unwrap();

    assert!(
        store.longest_prefix(&tokens).is_none(),
        "strict policy must reject quant mismatches"
    );
}

#[test]
fn longest_prefix_rejects_v1_entries_without_identity() {
    let base = tempdir("v1_reject");
    let opts = opts_at(&base, 1 << 20);
    let mut store = CacheStore::open(opts.clone()).unwrap();
    let tokens = vec![1u32, 2, 3, 4, 5, 6, 7, 8];

    // Simulate a v1 entry that has no model identity stamped on it.
    let mut e = make_entry(&opts, &tokens, 64);
    e.model = Default::default();
    // Bypass put()'s auto-stamping by writing directly.
    let path = opts.index_dir.join(format!("{}.kkv", e.sha));
    write_index_file(&path, &e).unwrap();
    store.reload_index().unwrap();

    // Default policy (SameModel) refuses to trust entries whose identity
    // is unknown — they could have been written by literally any model.
    assert!(
        store.longest_prefix(&tokens).is_none(),
        "v1 entries without identity must be rejected under SameModel policy"
    );
}

#[test]
fn put_stamps_running_server_identity_by_default() {
    let base = tempdir("auto_stamp");
    let opts = opts_at(&base, 1 << 20);
    let mut store = CacheStore::open(opts.clone()).unwrap();
    let tokens = vec![1u32, 2, 3, 4, 5];

    let mut e = make_entry(&opts, &tokens, 64);
    e.model = Default::default(); // pretend caller forgot to stamp it
    let sha = e.sha.clone();
    store.put(e).unwrap();

    // Reload and verify the stored entry has our server's identity.
    let store2 = CacheStore::open(opts.clone()).unwrap();
    let entry = store2.entries_iter().find(|x| x.sha == sha).expect("present");
    assert_eq!(entry.model.model_id, opts.model.model_id);
    assert_eq!(entry.model.tokenizer_hash, opts.model.tokenizer_hash);
    assert_eq!(entry.model.quant_signature, opts.model.quant_signature);
}

#[test]
fn put_with_reason_sets_save_reason() {
    use super::super::types::SaveReason;
    let base = tempdir("reason");
    let opts = opts_at(&base, 1 << 20);
    let mut store = CacheStore::open(opts.clone()).unwrap();
    let tokens = vec![1u32, 2, 3, 4, 5, 6];
    let entry = make_entry(&opts, &tokens, 64);
    let sha = entry.sha.clone();
    store.put_with_reason(entry, SaveReason::Shutdown).unwrap();

    let store2 = CacheStore::open(opts).unwrap();
    let e = store2.entries_iter().find(|x| x.sha == sha).expect("present");
    assert_eq!(e.save_reason, SaveReason::Shutdown);
}

#[test]
fn write_index_file_is_atomic_via_tmp_rename() {
    let base = tempdir("atomic");
    let opts = opts_at(&base, 1 << 20);
    let _ = CacheStore::open(opts.clone()).unwrap();
    let entry = make_entry(&opts, &[1, 2, 3, 4, 5], 32);
    let path = opts.index_dir.join(format!("{}.kkv", entry.sha));

    write_index_file(&path, &entry).unwrap();
    // After a successful write, the final file exists and the .tmp does not.
    assert!(path.exists());
    let tmp = tmp_path_for(&path);
    assert!(!tmp.exists(), "tmp file should be renamed away after write");

    // Overwriting an existing file must also succeed (Windows rename quirk).
    let mut updated = entry.clone();
    updated.hit_count = 99;
    write_index_file(&path, &updated).unwrap();
    let read_back = read_index_file(&path).unwrap();
    assert_eq!(read_back.hit_count, 99);
}

#[test]
fn reload_index_cleans_up_leftover_tmp_files_from_crash() {
    let base = tempdir("crash_tmp");
    let opts = opts_at(&base, 1 << 20);
    let _ = CacheStore::open(opts.clone()).unwrap();
    // Simulate a crash mid-write: a stray .kkv.tmp with garbage.
    let stray = opts.index_dir.join("00deadbeef.kkv.tmp");
    fs::write(&stray, b"half written\x00\x00").unwrap();
    assert!(stray.exists());

    // Reload should sweep it.
    let _ = CacheStore::open(opts.clone()).unwrap();
    assert!(!stray.exists(), "reload_index must clean up .kkv.tmp leftovers");
}

// ── Save-gate (plan_save_count) ─────────────────────────────────────

#[test]
fn plan_save_count_rejects_below_min_tokens() {
    let opts = opts_at(&tempdir("plan_min"), 1 << 20); // min_tokens = 4
    assert_eq!(plan_save_count(&opts, 3, true), None);
    assert_eq!(plan_save_count(&opts, 3, false), None);
}

#[test]
fn plan_save_count_enforces_cold_max_only_when_asked() {
    // cold_max_tokens = 1_000 in test opts.
    let opts = opts_at(&tempdir("plan_coldmax"), 1 << 20);
    // Over the cold cap: normal path skips it…
    assert_eq!(plan_save_count(&opts, 5_000, true), None);
    // …but the shutdown path (enforce=false) still saves it.
    assert!(plan_save_count(&opts, 5_000, false).is_some());
}

#[test]
fn plan_save_count_result_is_within_bounds() {
    // boundary_align_tokens = 4 in test opts → count aligns down to a
    // multiple of 4, stays >= min_tokens and <= n so tokens[..count] is safe.
    let opts = opts_at(&tempdir("plan_bounds"), 1 << 20);
    for n in [4u32, 5, 7, 8, 13, 100, 999] {
        if let Some(count) = plan_save_count(&opts, n, true) {
            assert!(count >= opts.min_tokens, "count {count} < min for n={n}");
            assert!(count <= n, "count {count} > n {n}");
            assert_eq!(count % opts.boundary_align_tokens, 0, "count {count} not aligned for n={n}");
        }
    }
}

/// The core correctness invariant of the whole cache: whatever prefix length
/// the SAVE path decides to persist (`plan_save_count` → SHA over that slice)
/// must be exactly what the RESTORE path can later find via `longest_prefix`
/// for any request that shares that prefix. If these two ever diverge, every
/// hit silently becomes a miss (or worse, a mismatch). This simulates the
/// proxy's save→match round-trip end to end at the store level.
#[test]
fn save_then_restore_round_trip_matches_at_planned_length() {
    let base = tempdir("round_trip");
    let opts = opts_at(&base, 1 << 20);
    let mut store = CacheStore::open(opts.clone()).unwrap();

    // A realistic repeated system+history prefix followed by a fresh turn.
    let session_tokens: Vec<u32> = (1000u32..1050).collect(); // 50 tokens
    let n = session_tokens.len() as u32;

    // SAVE side: exactly what spawn_save_after does.
    let save_count = plan_save_count(&opts, n, true).expect("session should be saved");
    let save_slice = &session_tokens[..save_count as usize];
    let saved_sha = sha256_tokens_hex(save_slice);
    store.put(make_entry(&opts, save_slice, 4096)).unwrap();

    // RESTORE side: a later request whose tokens START with the same prefix
    // (same history) plus a new user turn appended.
    let mut next_request = session_tokens.clone();
    next_request.extend_from_slice(&[7, 7, 7, 7, 7, 7]); // new turn, diverges after prefix

    let hit = store
        .longest_prefix(&next_request)
        .expect("restore path must find the saved prefix");
    assert_eq!(hit.sha, saved_sha, "restore matched a different SHA than was saved");
    assert_eq!(
        hit.prefix_token_count, save_count,
        "restore length must equal the planned save length"
    );
    // And the slot file the restore would load actually exists.
    assert!(Path::new(&hit.slotbin_path).exists(), "matched slot binary must exist on disk");
}

/// A request whose prefix is SHORTER than the saved slice (conversation was
/// truncated) must NOT match the longer saved entry — restoring more KV than
/// the request's tokens would corrupt the attention state.
#[test]
fn restore_does_not_match_when_request_shorter_than_saved_prefix() {
    let base = tempdir("shorter_req");
    let opts = opts_at(&base, 1 << 20);
    let mut store = CacheStore::open(opts.clone()).unwrap();

    let long: Vec<u32> = (1u32..=40).collect();
    let save_count = plan_save_count(&opts, long.len() as u32, true).unwrap();
    store.put(make_entry(&opts, &long[..save_count as usize], 1024)).unwrap();

    // A request with only the first 8 tokens — the saved prefix is longer,
    // so longest_prefix must not offer it (it filters n > tokens.len()).
    let short = &long[..8];
    assert!(
        store.longest_prefix(short).is_none(),
        "must never restore a prefix longer than the incoming request"
    );
}

#[test]
fn v1_index_file_with_missing_fields_still_loads_then_is_rejected_on_lookup() {
    // Synthesize a v1 file by hand: magic + version=1 + minimal JSON
    // that lacks `model` and `save_reason` fields.
    let base = tempdir("v1_compat");
    let opts = opts_at(&base, 1 << 20);
    let store = CacheStore::open(opts.clone()).unwrap();
    drop(store);

    let tokens = vec![1u32, 2, 3, 4, 5, 6];
    let sha = sha256_tokens_hex(&tokens);
    let slotbin = slotbin_path(&opts, &sha);
    fs::write(&slotbin, vec![0u8; 64]).unwrap();

    let json = serde_json::json!({
        "sha": sha,
        "prefix_token_count": tokens.len(),
        "ctx_size": 8192,
        "created_at": 100u64,
        "last_used_at": 100u64,
        "hit_count": 0u32,
        "slotbin_path": slotbin.to_string_lossy(),
        "slotbin_size": 64u64,
        "rendered_text": "",
        // intentionally NO `model`, NO `save_reason`
    });
    let mut bytes = Vec::new();
    bytes.extend_from_slice(KKV_MAGIC);
    bytes.extend_from_slice(&1u32.to_le_bytes()); // version=1
    bytes.extend_from_slice(&serde_json::to_vec(&json).unwrap());
    let path = opts.index_dir.join(format!("{}.kkv", sha));
    fs::write(&path, &bytes).unwrap();

    // Index loads fine (v1 is still readable)…
    let store = CacheStore::open(opts.clone()).unwrap();
    assert!(store.contains(&sha));

    // …but lookup refuses it because the identity is empty.
    assert!(
        store.longest_prefix(&tokens).is_none(),
        "v1 entries with empty identity must not be served under SameModel policy"
    );
}

// ── Message-boundary anchors (plan §2.6) ────────────────────────────

#[test]
fn anchor_aliases_tail_slot_and_is_found_after_a_mid_edit() {
    let base = tempdir("anchor_midedit");
    let opts = opts_at(&base, 1 << 20);
    let mut store = CacheStore::open(opts.clone()).unwrap();

    // Tail save covers 1..=40; a message boundary sits at token 20.
    let tail: Vec<u32> = (1u32..=40).collect();
    let save_count = plan_save_count(&opts, tail.len() as u32, true).unwrap();
    let tail_entry = make_entry(&opts, &tail[..save_count as usize], 4096);
    let tail_slot = tail_entry.slotbin_path.clone();
    store.put(tail_entry).unwrap();

    let anchor_toks: Vec<u32> = (1u32..=20).collect();
    let anchor_sha = sha256_tokens_hex(&anchor_toks);
    store
        .put_anchors(vec![KvCacheEntry {
            sha: anchor_sha.clone(),
            prefix_token_count: 20,
            ctx_size: 0,
            created_at: KvCacheEntry::now_unix(),
            last_used_at: KvCacheEntry::now_unix(),
            hit_count: 0,
            slotbin_path: tail_slot.clone(),
            slotbin_size: 999, // must be forced to 0 by put_anchors
            rendered_text: String::new(),
            model: opts.model.clone(),
            save_reason: super::super::types::SaveReason::Cold,
        }])
        .unwrap();

    // The anchor didn't add bytes and isn't counted as a save.
    let st = store.stats();
    assert_eq!(st.total_bytes, 4096);
    assert_eq!(st.anchor_saves, 1);

    // A mid-edited next turn: same first 20 tokens, then it diverges (a tool
    // block was rewritten) before the tail's token 40.
    let mut edited = anchor_toks.clone();
    edited.extend_from_slice(&[900, 901, 902, 903, 904, 905, 906, 907]);
    let hit = store
        .longest_prefix(&edited)
        .expect("anchor must cover the pre-edit boundary");
    assert_eq!(hit.sha, anchor_sha);
    assert_eq!(hit.prefix_token_count, 20);
    assert_eq!(hit.slotbin_path, tail_slot, "anchor restores the tail's slot file");
}

#[test]
fn evicting_the_tail_takes_its_anchors_and_frees_the_shared_slot() {
    let base = tempdir("anchor_evict");
    // Budget only fits one 4 KB slot.
    let opts = opts_at(&base, 5_000);
    let mut store = CacheStore::open(opts.clone()).unwrap();

    let a: Vec<u32> = (1u32..=40).collect();
    let mut a_entry = make_entry(&opts, &a[..plan_save_count(&opts, 40, true).unwrap() as usize], 4096);
    // Deterministically the LRU victim — `last_used_at` is unix *seconds*, so
    // a short sleep can't be relied on to make A older than B.
    a_entry.last_used_at = 1;
    let a_slot = a_entry.slotbin_path.clone();
    store.put(a_entry).unwrap();
    store
        .put_anchors(vec![KvCacheEntry {
            sha: sha256_tokens_hex(&a[..20]),
            prefix_token_count: 20,
            ctx_size: 0,
            created_at: KvCacheEntry::now_unix(),
            last_used_at: KvCacheEntry::now_unix(),
            hit_count: 0,
            slotbin_path: a_slot.clone(),
            slotbin_size: 0,
            rendered_text: String::new(),
            model: opts.model.clone(),
            save_reason: super::super::types::SaveReason::Anchor,
        }])
        .unwrap();
    assert_eq!(store.entries_iter().count(), 2);

    // A second real entry blows the budget → LRU evicts entry A (older).
    let b: Vec<u32> = (500u32..=540).collect();
    let b_entry = make_entry(&opts, &b[..plan_save_count(&opts, 41, true).unwrap() as usize], 4096);
    store.put(b_entry).unwrap();

    // A and its anchor are both gone; the shared slot file is deleted.
    assert!(store.longest_prefix(&a).is_none(), "tail A evicted");
    assert!(
        store.longest_prefix(&{
            let mut v = a[..20].to_vec();
            v.extend_from_slice(&[9, 9, 9, 9]);
            v
        }).is_none(),
        "orphaned anchor must be dropped with its tail"
    );
    assert!(!Path::new(&a_slot).exists(), "shared slot file freed on eviction");
}
