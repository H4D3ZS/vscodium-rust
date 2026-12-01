use super::*;

fn make_entry() -> KvCacheEntry {
    KvCacheEntry {
        sha: "deadbeef".into(),
        prefix_token_count: 1024,
        ctx_size: 8192,
        created_at: 100,
        last_used_at: 100,
        hit_count: 0,
        slotbin_path: "/tmp/none.slotbin".into(),
        slotbin_size: 4096,
        rendered_text: "hello".into(),
        model: ModelIdentity::default(),
        save_reason: SaveReason::Unknown,
    }
}

fn ident(id: &str, tok: &str, quant: &str) -> ModelIdentity {
    ModelIdentity {
        model_id: id.into(),
        tokenizer_hash: tok.into(),
        quant_signature: quant.into(),
    }
}

#[test]
fn touch_advances_last_used_and_hit_count() {
    let mut e = make_entry();
    e.touch();
    assert_eq!(e.hit_count, 1);
    // Unix-second granularity isn't enough to assert strict monotonicity
    // here, but the timestamp must at least be a recent unix second.
    assert!(e.last_used_at >= 100, "last_used_at didn't advance");
    e.touch();
    e.touch();
    assert_eq!(e.hit_count, 3);
}

#[test]
fn touch_saturates_hit_count() {
    let mut e = make_entry();
    e.hit_count = u32::MAX;
    e.touch();
    // Saturating add → still u32::MAX, no panic.
    assert_eq!(e.hit_count, u32::MAX);
}

#[test]
fn options_default_has_sane_values() {
    let o = KvCacheOptions::default();
    assert_eq!(o.proxy_port, 8090);
    assert_eq!(o.proxy_host, "127.0.0.1");
    assert!(o.upstream_url.starts_with("http://"));
    assert!(o.max_bytes > 0);
    assert!(o.min_tokens >= 1);
    // Sanity: index/slot dirs differ.
    assert_ne!(o.index_dir, o.slot_dir);
}

#[test]
fn compute_eta_with_zero_inputs_does_not_divide_by_zero() {
    // Both active and wall_clock_ms are clamped to 1 to dodge div-by-zero.
    let eta = RoutingTrace::compute_eta(0, 10, 0);
    assert!(eta.is_finite());
    // active=1, secs=0.001 → eta = 10 / (1 * 0.001) = 10_000
    assert!((eta - 10_000.0).abs() < 1e-6);
}

#[test]
fn compute_eta_basic_formula() {
    // active=200 tokens, out=100 tokens, wall=2_000 ms = 2.0 s
    // η = 100 / (200 * 2) = 0.25
    let eta = RoutingTrace::compute_eta(200, 100, 2_000);
    assert!((eta - 0.25).abs() < 1e-9);
}

#[test]
fn now_unix_returns_a_recent_timestamp() {
    // Should be after 2020-01-01.
    let now = KvCacheEntry::now_unix();
    assert!(now > 1_577_836_800);
}

// ── ModelIdentity::accepts ────────────────────────────────────────────

#[test]
fn same_model_policy_accepts_matching_id_and_tokenizer_regardless_of_quant() {
    let running = ident("llama-3.1-8b", "tok_a", "Q4_K_M");
    let stored_same_quant = ident("llama-3.1-8b", "tok_a", "Q4_K_M");
    let stored_diff_quant = ident("llama-3.1-8b", "tok_a", "IQ2_XXS");
    assert!(running.accepts(&stored_same_quant, ModelMatchPolicy::SameModel));
    assert!(running.accepts(&stored_diff_quant, ModelMatchPolicy::SameModel));
}

#[test]
fn same_model_policy_rejects_different_model_or_tokenizer() {
    let running = ident("llama-3.1-8b", "tok_a", "Q4_K_M");
    let other_model = ident("qwen3-30b-a3b", "tok_a", "Q4_K_M");
    let other_tokenizer = ident("llama-3.1-8b", "tok_b", "Q4_K_M");
    assert!(!running.accepts(&other_model, ModelMatchPolicy::SameModel));
    assert!(!running.accepts(&other_tokenizer, ModelMatchPolicy::SameModel));
}

#[test]
fn strict_policy_requires_exact_quant_match_too() {
    let running = ident("llama-3.1-8b", "tok_a", "Q4_K_M");
    let stored_diff_quant = ident("llama-3.1-8b", "tok_a", "IQ2_XXS");
    assert!(!running.accepts(&stored_diff_quant, ModelMatchPolicy::Strict));
    let stored_same_quant = ident("llama-3.1-8b", "tok_a", "Q4_K_M");
    assert!(running.accepts(&stored_same_quant, ModelMatchPolicy::Strict));
}

#[test]
fn permissive_policy_accepts_anything_including_v1_entries() {
    let running = ident("llama-3.1-8b", "tok_a", "Q4_K_M");
    let empty = ModelIdentity::default();
    let other = ident("anything", "else", "entirely");
    assert!(running.accepts(&empty, ModelMatchPolicy::Permissive));
    assert!(running.accepts(&other, ModelMatchPolicy::Permissive));
}

#[test]
fn v1_entry_with_empty_identity_is_rejected_in_strict_or_same_model() {
    // v1 entries have ModelIdentity::default(); we must not blindly trust
    // them under either non-permissive policy.
    let running = ident("llama-3.1-8b", "tok_a", "Q4_K_M");
    let v1 = ModelIdentity::default();
    assert!(!running.accepts(&v1, ModelMatchPolicy::SameModel));
    assert!(!running.accepts(&v1, ModelMatchPolicy::Strict));
}

#[test]
fn save_reason_default_is_unknown_and_serde_roundtrips() {
    let s = serde_json::to_string(&SaveReason::Cold).unwrap();
    assert_eq!(s, "\"cold\"");
    let back: SaveReason = serde_json::from_str("\"shutdown\"").unwrap();
    assert_eq!(back, SaveReason::Shutdown);
    assert_eq!(SaveReason::default(), SaveReason::Unknown);
}
