//! Post-response slot save and boundary-anchor bookkeeping.

use std::sync::Arc;

use super::store::{plan_save_count, sha256_tokens_hex, slotbin_path};
use super::types::{KvCacheEntry, SaveReason};
use super::proxy::*;

/// Information needed to do a slot save once the upstream response is done.
/// The proxy state itself (Arc<ProxyState>) is passed alongside this struct
/// so the post-stream task can lock the store without copying it.
pub(super) struct SaveAfterStream {
    pub(super) tokens: Arc<Vec<u32>>,
    pub(super) prefix_text: Arc<String>,
}

pub(super) async fn spawn_save_after(state: SharedProxy, save: SaveAfterStream) {
    let SaveAfterStream { tokens, prefix_text } = save;

    // Record this as the live session so a clean shutdown can flush it even
    // if min/max token gates below cause us to skip the regular save. The
    // shutdown flush re-applies the same gates, so this is just bookkeeping
    // for "what was the most recent thing the proxy saw?".
    state
        .note_live_session((*tokens).clone(), (*prefix_text).clone())
        .await;

    let n = tokens.len() as u32;
    // Normal cold/continued save path enforces cold_max (skip giant one-shots).
    let Some(save_count) = plan_save_count(&state.opts, n, true) else {
        return;
    };
    let save_tokens = &tokens[..save_count as usize];
    let sha = sha256_tokens_hex(save_tokens);

    // Skip if the prefix is already cached.
    {
        let s = state.store.lock().await;
        if s.contains(&sha) {
            return;
        }
    }

    // Save the slot. llama-server writes the file into its --slot-save-path
    // directory, which the IDE configures to match `state.opts.slot_dir`.
    let filename = format!("{}.slotbin", sha);
    if let Err(e) = state.client.save_slot(&filename).await {
        tracing::warn!("[kortex-kvcache] slot save failed: {}", e);
        return;
    }

    let slotbin = slotbin_path(&state.opts, &sha);
    let slotbin_size = std::fs::metadata(&slotbin).map(|m| m.len()).unwrap_or(0);

    let entry = KvCacheEntry {
        sha: sha.clone(),
        prefix_token_count: save_count,
        ctx_size: 0,
        created_at: KvCacheEntry::now_unix(),
        last_used_at: KvCacheEntry::now_unix(),
        hit_count: 0,
        slotbin_path: slotbin.to_string_lossy().into_owned(),
        slotbin_size,
        rendered_text: prefix_text.chars().take(2048).collect(),
        model: state.opts.model.clone(),
        save_reason: SaveReason::Cold,
    };

    {
        let mut s = state.store.lock().await;
        if let Err(e) = s.put_with_reason(entry, SaveReason::Cold) {
            tracing::warn!("[kortex-kvcache] put failed: {}", e);
            return;
        }
        tracing::info!(
            "[kortex-kvcache] SAVE sha={} ({} tokens, {:.1} MB)",
            &sha[..8],
            save_count,
            slotbin_size as f64 / (1024.0 * 1024.0)
        );
    }

    // Plan §2.6 — after the tail save, checkpoint the last few message
    // boundaries as anchor entries that alias this same slot file. On a later
    // mid-context edit, `longest_prefix` still finds a usable KV prefix up to
    // one of these boundaries where a raw longest-token-prefix match would have
    // diverged early. Off unless `KORTEX_KV_ANCHORS=1`.
    if state.anchors.enabled {
        write_boundary_anchors(&state, &tokens, save_count, &sha).await;
    }
}

/// Tokenise the last few message boundaries of the just-saved prefix and record
/// an [`SaveReason::Anchor`] index entry for each, all pointing at
/// `<tail_sha>.slotbin`.
pub(super) async fn write_boundary_anchors(
    state: &SharedProxy,
    tokens: &[u32],
    save_count: u32,
    tail_sha: &str,
) {
    let cfg = state.anchors;
    // Reconstruct the render text for the saved prefix so boundary offsets line
    // up with what was tokenised. `note_live_session` already stored the full
    // prefix_text; re-render from the live session to avoid threading it here.
    let render = {
        let g = state.live_session.lock().await;
        match g.as_ref() {
            Some(ls) => ls.prefix_text.clone(),
            None => return,
        }
    };
    let slotbin = slotbin_path(&state.opts, tail_sha)
        .to_string_lossy()
        .into_owned();

    let mut anchors: Vec<KvCacheEntry> = Vec::new();
    for byte_off in super::anchors::tail_boundary_offsets(&render, cfg.max_anchors) {
        let Some(sub) = render.get(..byte_off) else {
            continue;
        };
        if sub.is_empty() {
            continue;
        }
        let toks = match state.client.tokenize(sub).await {
            Ok(t) => t,
            Err(_) => continue,
        };
        let n = toks.len() as u32;
        // Must be a real prefix of the saved token stream, long enough to be
        // worth a restore, and comfortably short of the tail.
        if n < state.opts.min_tokens
            || n + cfg.min_gap_tokens >= save_count
            || (n as usize) > tokens.len()
            || tokens.get(..n as usize) != Some(&toks[..])
        {
            continue;
        }
        let asha = sha256_tokens_hex(&toks);
        anchors.push(KvCacheEntry {
            sha: asha,
            prefix_token_count: n,
            ctx_size: 0,
            created_at: KvCacheEntry::now_unix(),
            last_used_at: KvCacheEntry::now_unix(),
            hit_count: 0,
            slotbin_path: slotbin.clone(),
            slotbin_size: 0,
            rendered_text: sub.chars().take(2048).collect(),
            model: state.opts.model.clone(),
            save_reason: SaveReason::Anchor,
        });
    }

    if anchors.is_empty() {
        return;
    }
    let n_anchors = anchors.len();
    let mut s = state.store.lock().await;
    match s.put_anchors(anchors) {
        Ok(()) => tracing::info!(
            "[kortex-kvcache] +{} anchor(s) for sha={}",
            n_anchors,
            &tail_sha[..8]
        ),
        Err(e) => tracing::warn!("[kortex-kvcache] put_anchors failed: {}", e),
    }
}
