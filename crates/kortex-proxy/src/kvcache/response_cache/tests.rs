use super::*;

fn good_json() -> Vec<u8> {
    br#"{"choices":[{"index":0,"finish_reason":"stop","message":{"role":"assistant","content":"hi there"}}]}"#.to_vec()
}

fn good_sse() -> Vec<u8> {
    concat!(
        "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"hi\"}}]}\n\n",
        "data: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
        "data: [DONE]\n\n"
    )
    .as_bytes()
    .to_vec()
}

#[test]
fn key_is_stable_and_key_order_insensitive() {
    let c = ResponseCache::for_test(1 << 20, false);
    let a = br#"{"model":"m","temperature":0,"messages":[{"role":"user","content":"hi"}]}"#;
    let b = br#"{"messages":[{"content":"hi","role":"user"}],"temperature":0,"model":"m"}"#;
    let ka = c.key_for(a, "m1").unwrap();
    let kb = c.key_for(b, "m1").unwrap();
    assert_eq!(ka, kb);
    assert_eq!(ka.len(), 64);
}

#[test]
fn model_identity_changes_key() {
    let c = ResponseCache::for_test(1 << 20, false);
    let body = br#"{"temperature":0,"messages":[{"role":"user","content":"hi"}]}"#;
    assert_ne!(
        c.key_for(body, "model-a").unwrap(),
        c.key_for(body, "model-b").unwrap()
    );
}

#[test]
fn stream_flag_changes_key() {
    let c = ResponseCache::for_test(1 << 20, false);
    let no = br#"{"temperature":0,"messages":[{"role":"user","content":"hi"}]}"#;
    let yes = br#"{"temperature":0,"stream":true,"messages":[{"role":"user","content":"hi"}]}"#;
    assert_ne!(c.key_for(no, "m").unwrap(), c.key_for(yes, "m").unwrap());
}

#[test]
fn nondeterministic_rejected_unless_opted_in() {
    let strict = ResponseCache::for_test(1 << 20, false);
    let body = br#"{"temperature":0.7,"messages":[{"role":"user","content":"hi"}]}"#;
    assert!(strict.key_for(body, "m").is_none());

    let loose = ResponseCache::for_test(1 << 20, true);
    assert!(loose.key_for(body, "m").is_some());
}

#[test]
fn seed_makes_request_cacheable() {
    let c = ResponseCache::for_test(1 << 20, false);
    let body = br#"{"temperature":0.9,"seed":42,"messages":[{"role":"user","content":"hi"}]}"#;
    assert!(c.key_for(body, "m").is_some());
}

#[test]
fn empty_or_junk_body_has_no_key() {
    let c = ResponseCache::for_test(1 << 20, false);
    assert!(c.key_for(b"not json", "m").is_none());
    assert!(c.key_for(br#"{"temperature":0,"messages":[]}"#, "m").is_none());
}

#[test]
fn disabled_cache_never_keys_or_stores() {
    let c = ResponseCache::from_env(); // KORTEX_TIER2 unset in test env
    assert!(!c.enabled());
    let body = br#"{"temperature":0,"messages":[{"role":"user","content":"hi"}]}"#;
    assert!(c.key_for(body, "m").is_none());
}

#[test]
fn validate_accepts_good_and_rejects_bad() {
    assert!(ResponseCache::validate(200, false, &good_json()));
    assert!(ResponseCache::validate(200, true, &good_sse()));

    assert!(!ResponseCache::validate(500, false, &good_json()));
    assert!(!ResponseCache::validate(200, false, b""));
    assert!(!ResponseCache::validate(
        200,
        false,
        br#"{"error":{"message":"boom"}}"#
    ));
    // finished but empty completion
    assert!(!ResponseCache::validate(
        200,
        false,
        br#"{"choices":[{"finish_reason":"stop","message":{"role":"assistant","content":""}}]}"#
    ));
    // stream cut off before [DONE]
    assert!(!ResponseCache::validate(
        200,
        true,
        b"data: {\"choices\":[{\"delta\":{\"content\":\"hi\"}}]}\n\n"
    ));
    // stream that only carried an error
    assert!(!ResponseCache::validate(
        200,
        true,
        b"data: {\"error\":{\"message\":\"boom\"}}\n\ndata: [DONE]\n\n"
    ));
}

#[test]
fn store_get_roundtrip_and_miss_counts() {
    let c = ResponseCache::for_test(1 << 20, false);
    let resp = CachedResponse {
        status: 200,
        content_type: "application/json".into(),
        body: Bytes::from_static(b"{\"ok\":true}"),
        is_sse: false,
        model_id: "m1".into(),
        created_at: 0,
    };
    c.store("k1".into(), resp);
    assert_eq!(c.get("k1").unwrap().body.as_ref(), b"{\"ok\":true}");
    assert!(c.get("nope").is_none());

    let (hits, misses, stores, entries, _bytes) = c.stats();
    assert_eq!((hits, misses, stores, entries), (1, 1, 1, 1));
}

#[test]
fn lru_evicts_oldest_past_budget() {
    let c = ResponseCache::for_test(300, false);
    let mk = |n: usize| CachedResponse {
        status: 200,
        content_type: "application/json".into(),
        body: Bytes::from(vec![b'x'; n]),
        is_sse: false,
        model_id: "m".into(),
        created_at: 0,
    };
    c.store("a".into(), mk(120));
    c.store("b".into(), mk(120));
    // touch "a" so "b" is the LRU victim
    assert!(c.get("a").is_some());
    c.store("c".into(), mk(120)); // 360 > 300 → evict LRU ("b")
    assert!(c.get("a").is_some());
    assert!(c.get("b").is_none());
    assert!(c.get("c").is_some());
}

#[test]
fn oversized_entry_is_dropped() {
    let c = ResponseCache::for_test(100, false);
    c.store(
        "big".into(),
        CachedResponse {
            status: 200,
            content_type: "application/json".into(),
            body: Bytes::from(vec![b'x'; 200]),
            is_sse: false,
            model_id: "m".into(),
            created_at: 0,
        },
    );
    assert!(c.get("big").is_none());
}
