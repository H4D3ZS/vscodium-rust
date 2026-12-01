//! On-disk index + in-memory LRU for the Kortex Disk KV Cache.
//!
//! The cache is two parallel directories:
//!   - `index_dir/<sha>.kkv`  — small JSON sidecar with our metadata
//!   - `slot_dir/<sha>.slotbin` — opaque KV binary owned by llama-server
//!
//! On startup we walk `index_dir`, parse every `.kkv`, and build an in-memory
//! map keyed by SHA. Lookup is O(1); LRU eviction is O(n log n) and rare.

use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use super::types::{KvCacheEntry, KvCacheOptions, KvCacheStats, PrefixMatch, SaveReason};

const KKV_MAGIC: &[u8; 4] = b"KKVI";
/// Bumped from 1 → 2 when we added `model: ModelIdentity` and
/// `save_reason: SaveReason` fields. Both have `#[serde(default)]` so the
/// reader still accepts v1 files; we just treat their identity as empty and
/// let `ModelMatchPolicy::SameModel` (the default) reject them on lookup.
const KKV_VERSION: u32 = 2;
/// Suffix used for the in-flight write of an index file. The final commit is
/// an atomic rename of `.kkv.tmp` to `.kkv`, so a crash mid-write can never
/// leave a half-written `.kkv` in the directory. Mirrors ds4's pattern.
const KKV_TMP_SUFFIX: &str = ".kkv.tmp";

/// Compute SHA-256 over an LE-encoded u32 token stream.
///
/// This matches ds4's hashing scheme byte-for-byte except for the choice of
/// digest (ds4 uses SHA-1, we use SHA-256 because we already depend on `sha2`).
/// Tokens are hashed as little-endian u32 so prefix relationships are stable
/// across architectures.
pub fn sha256_tokens_hex(tokens: &[u32]) -> String {
    let mut h = Sha256::new();
    let mut buf = [0u8; 4];
    for &t in tokens {
        buf.copy_from_slice(&t.to_le_bytes());
        h.update(&buf);
    }
    let digest = h.finalize();
    let mut out = String::with_capacity(64);
    for b in digest.iter() {
        out.push_str(&format!("{:02x}", b));
    }
    out
}

/// File representation: 8 bytes header + JSON-serialised KvCacheEntry.
/// Reserved for the v2 binary index format (currently we use plain JSON files
/// keyed by SHA-256). Marked dead_code so it doesn't show up as a build warning.
#[allow(dead_code)]
#[derive(Debug, Clone, Serialize, Deserialize)]
struct KkvHeader {
    magic: [u8; 4],
    version: u32,
}

/// In-memory store. Holds every index file's metadata, plus aggregate stats.
pub struct CacheStore {
    pub opts: KvCacheOptions,
    entries: HashMap<String, KvCacheEntry>,
    stats: KvCacheStats,
}

impl CacheStore {
    pub fn open(opts: KvCacheOptions) -> Result<Self> {
        fs::create_dir_all(&opts.index_dir)?;
        fs::create_dir_all(&opts.slot_dir)?;

        let mut store = Self {
            opts,
            entries: HashMap::new(),
            stats: KvCacheStats::default(),
        };
        store.reload_index()?;
        Ok(store)
    }

    pub fn reload_index(&mut self) -> Result<()> {
        self.entries.clear();
        let mut total_bytes: u64 = 0;
        let read_dir = match fs::read_dir(&self.opts.index_dir) {
            Ok(r) => r,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e.into()),
        };
        for ent in read_dir {
            let ent = match ent {
                Ok(e) => e,
                Err(_) => continue,
            };
            let path = ent.path();
            // Garbage-collect leftover .kkv.tmp from a previous crash mid-write.
            if path.file_name()
                .and_then(|s| s.to_str())
                .map(|s| s.ends_with(KKV_TMP_SUFFIX))
                .unwrap_or(false)
            {
                let _ = fs::remove_file(&path);
                continue;
            }
            if path.extension().and_then(|s| s.to_str()) != Some("kkv") {
                continue;
            }
            match read_index_file(&path) {
                Ok(entry) => {
                    // Verify the slot file still exists; orphaned indices are dead weight.
                    if !Path::new(&entry.slotbin_path).exists() {
                        let _ = fs::remove_file(&path);
                        continue;
                    }
                    total_bytes = total_bytes.saturating_add(entry.slotbin_size);
                    self.entries.insert(entry.sha.clone(), entry);
                }
                Err(_) => {
                    // Corrupt index file. Drop it.
                    let _ = fs::remove_file(&path);
                }
            }
        }
        self.stats.entries = self.entries.len() as u32;
        self.stats.total_bytes = total_bytes;
        Ok(())
    }

    /// Look up the longest cached prefix of `tokens`. The search is bounded to
    /// distinct lengths present in the cache so the worst case is
    /// O(unique_lengths). Entries are filtered against the running server's
    /// model identity per `opts.match_policy` so a cache populated by model A
    /// can never silently corrupt model B's attention state.
    pub fn longest_prefix(&self, tokens: &[u32]) -> Option<PrefixMatch> {
        if tokens.len() < self.opts.min_tokens as usize {
            return None;
        }

        // Collect distinct (prefix_token_count) values that fit, sorted descending.
        let mut candidate_lengths: Vec<u32> = self
            .entries
            .values()
            .map(|e| e.prefix_token_count)
            .filter(|n| (*n as usize) <= tokens.len() && *n >= self.opts.min_tokens)
            .collect();
        candidate_lengths.sort_unstable_by(|a, b| b.cmp(a));
        candidate_lengths.dedup();

        for k in candidate_lengths {
            let sha = sha256_tokens_hex(&tokens[..k as usize]);
            if let Some(e) = self.entries.get(&sha) {
                // Reject entries whose model identity doesn't match the running
                // server's per the configured policy. This is the load-time
                // gate ds4 implements via --kv-cache-reject-different-quant.
                if !self.opts.model.accepts(&e.model, self.opts.match_policy) {
                    continue;
                }
                return Some(PrefixMatch {
                    sha,
                    prefix_token_count: e.prefix_token_count,
                    slotbin_path: e.slotbin_path.clone(),
                });
            }
        }
        None
    }

    /// Mark a hit on an entry: bump `last_used_at`, increment `hit_count`,
    /// rewrite the index file.
    pub fn touch(&mut self, sha: &str) -> Result<()> {
        if let Some(e) = self.entries.get_mut(sha) {
            e.touch();
            let path = self.opts.index_dir.join(format!("{}.kkv", sha));
            write_index_file(&path, e)?;
            self.stats.hits = self.stats.hits.saturating_add(1);
        }
        Ok(())
    }

    pub fn record_miss(&mut self) {
        self.stats.misses = self.stats.misses.saturating_add(1);
    }

    pub fn record_skipped_tokens(&mut self, n: u32) {
        self.stats.tokens_skipped = self.stats.tokens_skipped.saturating_add(n as u64);
    }

    /// Persist a freshly-saved cache entry. Caller has already written the
    /// `.slotbin` file via llama-server's slot-save endpoint.
    ///
    /// The entry is stamped with the running server's `model` identity from
    /// `opts.model` so later loads (possibly from a different server start)
    /// can reject it if the model changed underneath. Caller sets the
    /// `save_reason` so observability traces tell us why each entry exists.
    pub fn put(&mut self, mut entry: KvCacheEntry) -> Result<()> {
        // Stamp current model identity unless the caller already set one.
        if entry.model.model_id.is_empty() {
            entry.model = self.opts.model.clone();
        }
        // Update size from disk to make sure we account accurately.
        entry.slotbin_size = fs::metadata(&entry.slotbin_path).map(|m| m.len()).unwrap_or(0);
        let path = self.opts.index_dir.join(format!("{}.kkv", entry.sha));
        write_index_file(&path, &entry)?;
        self.stats.total_bytes = self
            .stats
            .total_bytes
            .saturating_add(entry.slotbin_size);
        self.stats.saves = self.stats.saves.saturating_add(1);
        self.entries.insert(entry.sha.clone(), entry);
        self.stats.entries = self.entries.len() as u32;
        self.evict_to_budget()?;
        Ok(())
    }

    /// Like [`Self::put`] but caller specifies the [`SaveReason`] explicitly.
    /// This is the path the proxy uses for cold/continued/evict/shutdown saves.
    pub fn put_with_reason(&mut self, mut entry: KvCacheEntry, reason: SaveReason) -> Result<()> {
        entry.save_reason = reason;
        self.put(entry)
    }

    /// How many resident entries point at `slotbin_path`.
    fn slotbin_refcount(&self, slotbin_path: &str) -> usize {
        self.entries
            .values()
            .filter(|e| e.slotbin_path == slotbin_path)
            .count()
    }

    /// Persist message-boundary **anchor** entries (plan §2.6). Each aliases an
    /// already-saved entry's `.slotbin` file, so:
    ///   - it is stamped `SaveReason::Anchor` and its `slotbin_size` is forced
    ///     to 0 (the bytes are already counted against the tail entry),
    ///   - it does **not** bump `saves` or `total_bytes` and does **not**
    ///     trigger eviction.
    /// An anchor whose target slot file is missing, or whose sha already
    /// exists, is skipped.
    pub fn put_anchors(&mut self, anchors: Vec<KvCacheEntry>) -> Result<()> {
        for mut a in anchors {
            if self.entries.contains_key(&a.sha) {
                continue;
            }
            if !Path::new(&a.slotbin_path).exists() {
                continue;
            }
            a.save_reason = SaveReason::Anchor;
            a.slotbin_size = 0;
            let path = self.opts.index_dir.join(format!("{}.kkv", a.sha));
            write_index_file(&path, &a)?;
            self.entries.insert(a.sha.clone(), a);
            self.stats.anchor_saves = self.stats.anchor_saves.saturating_add(1);
        }
        self.stats.entries = self.entries.len() as u32;
        Ok(())
    }

    pub fn contains(&self, sha: &str) -> bool {
        self.entries.contains_key(sha)
    }

    pub fn stats(&self) -> KvCacheStats {
        self.stats.clone()
    }

    pub fn entries_iter(&self) -> impl Iterator<Item = &KvCacheEntry> {
        self.entries.values()
    }

    /// LRU eviction. Sort by last_used_at ascending, drop until we're under budget.
    fn evict_to_budget(&mut self) -> Result<()> {
        if self.stats.total_bytes <= self.opts.max_bytes {
            return Ok(());
        }
        // Only real (non-anchor, byte-carrying) entries drive eviction order;
        // anchors are freeloaders on another entry's slot file.
        let mut shas: Vec<(String, u64, u64)> = self
            .entries
            .values()
            .filter(|e| e.save_reason != SaveReason::Anchor)
            .map(|e| (e.sha.clone(), e.last_used_at, e.slotbin_size))
            .collect();
        shas.sort_by(|a, b| a.1.cmp(&b.1));

        for (sha, _, size) in shas {
            if self.stats.total_bytes <= self.opts.max_bytes {
                break;
            }
            let _ = fs::remove_file(self.opts.index_dir.join(format!("{}.kkv", sha)));
            if let Some(e) = self.entries.remove(&sha) {
                // Delete the slot file only once nothing else references it, then
                // drop every anchor that was aliasing it (their slot is gone).
                if self.slotbin_refcount(&e.slotbin_path) == 0 {
                    let _ = fs::remove_file(&e.slotbin_path);
                } else {
                    let orphans: Vec<String> = self
                        .entries
                        .values()
                        .filter(|o| o.slotbin_path == e.slotbin_path)
                        .map(|o| o.sha.clone())
                        .collect();
                    for osha in orphans {
                        let _ = fs::remove_file(
                            self.opts.index_dir.join(format!("{}.kkv", osha)),
                        );
                        self.entries.remove(&osha);
                    }
                    let _ = fs::remove_file(&e.slotbin_path);
                }
            }
            self.stats.total_bytes = self.stats.total_bytes.saturating_sub(size);
            self.stats.evictions = self.stats.evictions.saturating_add(1);
        }
        self.stats.entries = self.entries.len() as u32;
        Ok(())
    }
}

fn read_index_file(path: &Path) -> Result<KvCacheEntry> {
    let mut f = fs::File::open(path)?;
    let mut head = [0u8; 8];
    f.read_exact(&mut head)?;
    if &head[0..4] != KKV_MAGIC {
        return Err(anyhow!("bad magic in {}", path.display()));
    }
    let version = u32::from_le_bytes([head[4], head[5], head[6], head[7]]);
    // Accept any version up to the current one. v1 and v2 are JSON-compatible
    // because the new fields use `#[serde(default)]`; future bumps that break
    // wire compat MUST gate here explicitly.
    if version == 0 || version > KKV_VERSION {
        return Err(anyhow!("unsupported kkv version {}", version));
    }
    let mut json = Vec::new();
    f.read_to_end(&mut json)?;
    let entry: KvCacheEntry = serde_json::from_slice(&json)?;
    Ok(entry)
}

/// Atomic write: serialize to `<path>.tmp`, flush+sync, then rename to `<path>`.
/// On every supported OS rename(2) of a same-filesystem file is atomic, so a
/// crash mid-write either leaves the old file intact (rename never happened)
/// or the new file complete (rename succeeded). Mirrors ds4's pattern.
fn write_index_file(path: &Path, entry: &KvCacheEntry) -> Result<()> {
    let tmp = tmp_path_for(path);
    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(KKV_MAGIC)?;
        f.write_all(&KKV_VERSION.to_le_bytes())?;
        let json = serde_json::to_vec(entry)?;
        f.write_all(&json)?;
        // Make the kernel actually push bytes before we rename, otherwise on a
        // crash the rename can land but the data pages stay zeroed.
        let _ = f.sync_all();
    }
    // On Windows, rename() refuses to overwrite an existing file; remove first.
    // The window between remove and rename is acceptable: an interrupted
    // rewrite leaves the tmp file behind which reload_index cleans up.
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    fs::rename(&tmp, path)?;
    Ok(())
}

fn tmp_path_for(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_os_string();
    s.push(".tmp");
    PathBuf::from(s)
}

/// Convenience: compute the slot binary path for a given SHA inside `slot_dir`.
pub fn slotbin_path(opts: &KvCacheOptions, sha: &str) -> PathBuf {
    opts.slot_dir.join(format!("{}.slotbin", sha))
}

/// Align a token count down to the boundary specified in opts, then trim by
/// `boundary_trim_tokens` to dodge BPE re-tokenization mismatches.
pub fn align_save_count(opts: &KvCacheOptions, full_count: u32) -> u32 {
    let trimmed = full_count.saturating_sub(opts.boundary_trim_tokens);
    if opts.boundary_align_tokens == 0 {
        return trimmed;
    }
    let aligned = (trimmed / opts.boundary_align_tokens) * opts.boundary_align_tokens;
    aligned.max(opts.min_tokens)
}

/// Decide how many prefix tokens to persist for a session of `n_tokens`, or
/// `None` when this session must not be saved.
///
/// This is the single source of truth for the save gate. The proxy's normal
/// cold/continued save path calls it with `enforce_cold_max = true` (huge
/// one-shot prompts aren't worth a slot); the shutdown flush calls it with
/// `false`, because a clean shutdown should persist even a long live session.
/// Both paths MUST derive the saved prefix length identically — otherwise one
/// path can save a prefix keyed at a length the other (and `longest_prefix`)
/// never searches for, producing silent cache misses. Keeping the arithmetic
/// here guarantees the save side and the match side agree.
///
/// The returned count is always `>= min_tokens` and `<= n_tokens`, so the
/// caller can slice `tokens[..count]` without a bounds check.
pub fn plan_save_count(opts: &KvCacheOptions, n_tokens: u32, enforce_cold_max: bool) -> Option<u32> {
    if n_tokens < opts.min_tokens {
        return None;
    }
    if enforce_cold_max && n_tokens > opts.cold_max_tokens {
        return None;
    }
    let save_count = align_save_count(opts, n_tokens);
    if save_count < opts.min_tokens {
        return None;
    }
    Some(save_count)
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_index;
