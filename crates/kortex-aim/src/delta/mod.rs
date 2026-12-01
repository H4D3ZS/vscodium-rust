//! Keeping retrieval current between full rebuilds.
//!
//! # Why an overlay instead of mutating the catalog
//!
//! The obvious design is "call `IdMapIndex::remove` on the stale chunks
//! and add the new ones". That works for the index — it is in memory and
//! `remove` is O(1) — but the index is only one of four things a chunk
//! lives in. Its text is in a packed zstd payload, its path is in a
//! string heap, and its extent is in a fixed-stride chunk table, all
//! inside a memory-mapped container whose section offsets are baked into
//! the header. Inserting one chunk shifts every offset after it.
//!
//! On this workspace that container is 179 MB. Rewriting it on every
//! file save is not a tuning problem, it is the wrong shape.
//!
//! So the base catalog stays immutable and edits accumulate in a
//! [`DeltaLayer`] held in memory: re-chunked text and vectors for
//! touched files, plus a shadow set naming the paths whose base chunks
//! are now stale. [`LiveCatalog`] searches both and merges. This is the
//! same split an LSM tree makes, for the same reason — the base is large
//! and cold, the delta is small and hot.
//!
//! Brute-force cosine over the delta is the default and correct choice:
//! a coding session touches tens of files, so the delta holds hundreds of
//! vectors at most; scoring 500 × 1536 floats takes microseconds, far below
//! the millisecond-scale quantized search it rides alongside. For an unusually
//! large delta (heavy multi-file editing) [`DeltaLayer::search`] adds a ternary
//! sign-code pre-filter (see [`crate::ternary`]) that narrows the candidate set
//! before the exact f32 rerank — the final scores stay exact, only the
//! candidate set is approximated, and it engages only past a size threshold.
//!
//! The delta is not persisted. It is rebuilt by re-reading changed files
//! at startup or discarded by a full `aim-index build`, and treating it
//! as a cache means a crash can never leave a half-written catalog.

use std::collections::{HashMap, HashSet};

use crate::chunk::SourceChunk;
use crate::embed::{cosine, normalize};
use crate::ternary::{tau_for, TernaryVec};
use crate::error::AimError;

/// A chunk living in the delta layer, held uncompressed and unquantized.
#[derive(Debug, Clone)]
pub struct LiveChunk {
    pub path: String,
    pub line_start: u32,
    pub line_end: u32,
    pub text: String,
    /// L2-normalized embedding, in the base catalog's vector space.
    pub vector: Vec<f32>,
    pub token_estimate: u32,
    /// Ternary sign code of `vector`, filled by [`DeltaLayer::update_file`].
    /// Used as a coarse pre-filter when the delta layer is large; `None` until
    /// the chunk enters the layer.
    pub(crate) ternary: Option<TernaryVec>,
}

/// Edits layered over an immutable base catalog.
#[derive(Debug, Default)]
pub struct DeltaLayer {
    dim: usize,
    /// Current chunks for each edited path.
    live: HashMap<String, Vec<LiveChunk>>,
    /// Paths whose base-catalog chunks must be ignored. A deleted file
    /// is shadowed with no live chunks.
    shadowed: HashSet<String>,
}

impl DeltaLayer {
    /// Create an empty layer for `dim`-dimensional vectors.
    pub fn new(dim: usize) -> Self {
        Self {
            dim,
            live: HashMap::new(),
            shadowed: HashSet::new(),
        }
    }

    /// Vector dimension this layer expects.
    pub fn dim(&self) -> usize {
        self.dim
    }

    /// Replace the chunks for one path.
    ///
    /// Shadows the path unconditionally, including when `chunks` is
    /// empty: a file edited down to whitespace still has stale chunks in
    /// the base that must stop being retrieved.
    pub fn update_file(&mut self, path: &str, mut chunks: Vec<LiveChunk>) -> Result<(), AimError> {
        let tau = tau_for(self.dim, ternary_alpha());
        for chunk in &mut chunks {
            if chunk.vector.len() != self.dim {
                return Err(AimError::DimMismatch {
                    catalog: self.dim,
                    got: chunk.vector.len(),
                });
            }
            // Centralised here so every entry path into the layer gets a code.
            if chunk.ternary.is_none() {
                chunk.ternary = Some(TernaryVec::from_f32(&chunk.vector, tau));
            }
        }
        let path = normalize_path(path);
        self.shadowed.insert(path.clone());
        if chunks.is_empty() {
            self.live.remove(&path);
        } else {
            self.live.insert(path, chunks);
        }
        Ok(())
    }

    /// Mark a path deleted: its base chunks stop being retrieved and it
    /// contributes nothing new.
    pub fn remove_file(&mut self, path: &str) {
        let path = normalize_path(path);
        self.live.remove(&path);
        self.shadowed.insert(path);
    }

    /// Handle a rename as a delete of `from` plus an update of `to`.
    pub fn rename_file(
        &mut self,
        from: &str,
        to: &str,
        chunks: Vec<LiveChunk>,
    ) -> Result<(), AimError> {
        self.remove_file(from);
        self.update_file(to, chunks)
    }

    /// True when this path's base-catalog chunks must be ignored.
    pub fn is_shadowed(&self, path: &str) -> bool {
        self.shadowed.contains(&normalize_path(path))
    }

    /// Number of live chunks across all edited files.
    pub fn len(&self) -> usize {
        self.live.values().map(|v| v.len()).sum()
    }

    /// True when nothing has been edited.
    pub fn is_empty(&self) -> bool {
        self.live.is_empty() && self.shadowed.is_empty()
    }

    /// Paths currently shadowed.
    pub fn shadowed_paths(&self) -> impl Iterator<Item = &str> {
        self.shadowed.iter().map(|s| s.as_str())
    }

    /// Forget every edit.
    pub fn clear(&mut self) {
        self.live.clear();
        self.shadowed.clear();
    }

    /// Top-`k` live chunks by cosine similarity, best first.
    ///
    /// Coarse-to-fine for a large delta: a ternary popcount scan (no
    /// multiplies, cache-resident) narrows to a candidate set, then the exact
    /// f32 cosine reranks it — so the returned scores are always exact and only
    /// the *candidate set* is approximated. Engages only past
    /// `KORTEX_TERNARY_MIN_CHUNKS` (default 2048); a small delta stays on the
    /// direct scan, which is already microsecond-fast.
    pub fn search(&self, query: &[f32], k: usize) -> Vec<(f32, &LiveChunk)> {
        self.search_inner(query, k, ternary_min())
    }

    /// `search` with an explicit ternary-engage threshold (`min`). Exposed for
    /// tests, which compare the coarse-to-fine path against the exhaustive one.
    pub(crate) fn search_inner(&self, query: &[f32], k: usize, min: usize) -> Vec<(f32, &LiveChunk)> {
        if k == 0 || query.len() != self.dim {
            return Vec::new();
        }
        let all: Vec<&LiveChunk> = self.live.values().flatten().collect();

        // Narrow to a candidate set. For a large delta, ternary pre-filter;
        // otherwise every chunk is a candidate (the previous exact behaviour).
        let candidates: Vec<&LiveChunk> = if all.len() >= min && self.dim >= 64 {
            let tau = tau_for(self.dim, ternary_alpha());
            let qt = TernaryVec::from_f32(query, tau);
            // Keep generously many candidates so the exact rerank still finds
            // the true top-k (tools/ternary-dot: top-50 holds ~0.998 of top-10).
            let n = (k * 8).max(64).min(all.len());
            let mut coarse: Vec<(i32, usize)> = all
                .iter()
                .enumerate()
                .map(|(i, c)| {
                    let s = c.ternary.as_ref().map(|t| qt.dot(t)).unwrap_or(i32::MIN);
                    (s, i)
                })
                .collect();
            if n < coarse.len() {
                coarse.select_nth_unstable_by(n, |a, b| b.0.cmp(&a.0));
                coarse.truncate(n);
            }
            coarse.into_iter().map(|(_, i)| all[i]).collect()
        } else {
            all
        };

        // Exact f32 rerank of the candidate set — parallel above 512.
        let mut scored: Vec<(f32, &LiveChunk)> = if candidates.len() >= 512 {
            use rayon::prelude::*;
            candidates
                .par_iter()
                .map(|&c| (cosine(query, &c.vector), c))
                .filter(|(s, _)| s.is_finite())
                .collect()
        } else {
            candidates
                .iter()
                .map(|&c| (cosine(query, &c.vector), c))
                .filter(|(s, _)| s.is_finite())
                .collect()
        };

        // Ties break on path and line so results are deterministic;
        // HashMap iteration order is not.
        scored.sort_by(|a, b| {
            b.0.partial_cmp(&a.0)
                .unwrap()
                .then_with(|| a.1.path.cmp(&b.1.path))
                .then_with(|| a.1.line_start.cmp(&b.1.line_start))
        });
        scored.truncate(k);
        scored
    }
}

/// tau multiplier for delta ternary codes (`KORTEX_TERNARY_ALPHA`, default 0.3).
fn ternary_alpha() -> f32 {
    std::env::var("KORTEX_TERNARY_ALPHA")
        .ok()
        .and_then(|v| v.parse::<f32>().ok())
        .filter(|a| *a > 0.0 && *a < 2.0)
        .unwrap_or(0.3)
}

/// Delta size at/above which the ternary pre-filter engages. **Off by
/// default** (`usize::MAX`): the coarse ternary funnel is a measured but
/// data-dependent approximation of the candidate set (see `tools/ternary-dot`
/// and [`crate::ternary`]), and the default delta embedder is the sparse
/// feature-hash one for which it is not yet validated. Set
/// `KORTEX_TERNARY_MIN_CHUNKS` to a value like 2048 to enable it once you have
/// validated recall on your own dense embeddings.
fn ternary_min() -> usize {
    std::env::var("KORTEX_TERNARY_MIN_CHUNKS")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(usize::MAX)
}

/// Normalize separators so a path from a file watcher matches one stored
/// by the indexer.
fn normalize_path(path: &str) -> String {
    path.replace('\\', "/")
}

mod live;
#[cfg(test)]
mod tests;

pub use live::LiveCatalog;
