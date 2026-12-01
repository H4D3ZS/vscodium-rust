//! [`LiveCatalog`]: an immutable base catalog queried together with its delta layer.

use super::*;
use crate::catalog::{Catalog, Hit, PageFaultResult, RetrievalConfig};

/// A base catalog plus its delta layer, queried as one.
pub struct LiveCatalog {
    base: Catalog,
    delta: DeltaLayer,
}

impl LiveCatalog {
    /// Wrap a catalog with an empty delta layer.
    pub fn new(base: Catalog) -> Self {
        let dim = base.dim();
        Self {
            base,
            delta: DeltaLayer::new(dim),
        }
    }

    /// The immutable base catalog.
    pub fn base(&self) -> &Catalog {
        &self.base
    }

    /// The delta layer, for applying edits.
    pub fn delta_mut(&mut self) -> &mut DeltaLayer {
        &mut self.delta
    }

    /// The delta layer.
    pub fn delta(&self) -> &DeltaLayer {
        &self.delta
    }

    /// Embedding dimension.
    pub fn dim(&self) -> usize {
        self.base.dim()
    }

    /// Chunk the given text and install it as the current state of
    /// `path`, embedding with `embedder`.
    ///
    /// This is the whole ingest path for one edited file.
    pub fn ingest_file(
        &mut self,
        path: &str,
        contents: &str,
        embedder: &crate::embed::HashEmbedder,
        cfg: &crate::chunk::ChunkConfig,
    ) -> Result<usize, AimError> {
        let chunks = crate::chunk::chunk_source(path, contents, cfg);
        let live: Result<Vec<LiveChunk>, AimError> = chunks
            .into_iter()
            .map(|c: SourceChunk| {
                let vector = embedder.embed_with_path(&c.path, &c.text)?;
                Ok(LiveChunk {
                    token_estimate: c.token_estimate(),
                    path: c.path,
                    line_start: c.line_start,
                    line_end: c.line_end,
                    text: c.text,
                    vector,
                    ternary: None,
                })
            })
            .collect();

        let live = live?;
        let count = live.len();
        self.delta.update_file(path, live)?;
        Ok(count)
    }

    /// The gist, adjusted for the delta.
    ///
    /// The base gist is the L2-normalized mean of every chunk vector, so
    /// it updates by removing the shadowed contributions and adding the
    /// live ones. That is arithmetic on a mean — there is no holographic
    /// binding here to invert.
    ///
    /// Approximate on one point: the number of base chunks each shadowed
    /// path contributed is known, but their summed vectors are not
    /// recoverable from the normalized mean alone. The live vectors are
    /// therefore blended in proportionally rather than exactly. The gist
    /// is only a coarse "is this query about this workspace" signal, so
    /// the approximation costs nothing that matters; ranking never
    /// consults it.
    pub fn gist(&self) -> Vec<f32> {
        let base = self.base.gist();
        if self.delta.is_empty() {
            return base.to_vec();
        }

        let base_n = self.base.len().max(1) as f32;
        let mut acc: Vec<f32> = base.iter().map(|x| x * base_n).collect();

        for chunk in self.delta.live.values().flatten() {
            for (a, v) in acc.iter_mut().zip(&chunk.vector) {
                *a += *v;
            }
        }
        normalize(&mut acc);
        acc
    }

    /// Retrieve, merging base and delta results.
    ///
    /// Base hits from shadowed paths are discarded, so an edited file is
    /// never served from the stale catalog — that is the whole point,
    /// since a stale hit carries line numbers that no longer exist.
    pub fn page_fault(
        &self,
        query: &[f32],
        cfg: &RetrievalConfig,
    ) -> Result<PageFaultResult, AimError> {
        self.page_fault_inner(query, cfg, None)
    }

    /// Retrieval restricted to paths containing one of `substrings`.
    ///
    /// Applies to both tiers: the base is searched through turbovec's
    /// allowlist, and delta chunks are filtered by the same substrings.
    /// Scoping only the base would let an edited file outside the scope
    /// leak into a request that named a specific file.
    pub fn page_fault_scoped(
        &self,
        query: &[f32],
        cfg: &RetrievalConfig,
        path_substrings: &[&str],
    ) -> Result<PageFaultResult, AimError> {
        let matches_scope = |path: &str| {
            path_substrings
                .iter()
                .any(|s| !s.is_empty() && path.contains(s))
        };
        let base_ids = self.base.chunks_matching_paths(path_substrings);
        let delta_matches = self
            .delta
            .live
            .keys()
            .any(|p| matches_scope(p));

        // Nothing anywhere matched the hint, so it was probably wrong.
        // A corpus-wide search beats returning nothing.
        if base_ids.is_empty() && !delta_matches {
            return self.page_fault(query, cfg);
        }
        self.page_fault_inner(query, cfg, Some(path_substrings))
    }

    /// Pin the hottest base chunks into physical RAM. Delta chunks are
    /// already resident, so only the base needs locking.
    pub fn pin_chunks(&self, chunk_ids: &[u64], budget_bytes: usize) -> crate::heat::PinReport {
        self.base.pin_chunks(chunk_ids, budget_bytes)
    }

    fn page_fault_inner(
        &self,
        query: &[f32],
        cfg: &RetrievalConfig,
        scope: Option<&[&str]>,
    ) -> Result<PageFaultResult, AimError> {
        if query.len() != self.dim() {
            return Err(AimError::DimMismatch {
                catalog: self.dim(),
                got: query.len(),
            });
        }

        // Over-fetch from the base: shadowed hits are dropped after
        // scoring, and without headroom a heavily-edited session could
        // filter the candidate list down to nothing.
        let base_k = cfg.candidates.saturating_mul(2).max(cfg.candidates);
        let in_scope = |path: &str| match scope {
            None => true,
            Some(subs) => subs.iter().any(|s| !s.is_empty() && path.contains(s)),
        };

        let mut candidates: Vec<(f32, Option<u64>, Option<&LiveChunk>)> = Vec::new();

        let base_hits = match scope {
            Some(subs) => {
                let allowed = self.base.chunks_matching_paths(subs);
                self.base.search_scoped(query, base_k, &allowed)?
            }
            None => self.base.search(query, base_k)?,
        };
        for (score, id) in base_hits {
            let path = self.base.chunk_path(id)?;
            if self.delta.is_shadowed(path) {
                continue;
            }
            candidates.push((score, Some(id), None));
        }
        for (score, chunk) in self.delta.search(query, cfg.candidates) {
            if !in_scope(&chunk.path) {
                continue;
            }
            candidates.push((score, None, Some(chunk)));
        }

        candidates.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
        let best_score = candidates.first().map(|(s, _, _)| *s).unwrap_or(0.0);
        let cutoff = cfg
            .fault_threshold
            .max(best_score * cfg.relative_floor.clamp(0.0, 1.0));

        let mut hits: Vec<Hit> = Vec::new();
        let mut spent = 0u32;
        let mut dropped = 0usize;
        let mut seen: Vec<(String, u32, u32)> = Vec::new();

        for (score, base_id, live) in candidates {
            if score < cutoff {
                break;
            }
            if hits.len() >= cfg.max_chunks {
                dropped += 1;
                continue;
            }

            let hit = match (base_id, live) {
                (Some(id), _) => {
                    let (line_start, line_end, token_estimate) = self
                        .base
                        .chunk_extent(id)
                        .ok_or(AimError::UnknownChunk(id))?;
                    Hit {
                        chunk_id: id,
                        path: self.base.chunk_path(id)?.to_string(),
                        line_start,
                        line_end,
                        score,
                        token_estimate,
                        text: self.base.inflate(id)?,
                    }
                }
                (None, Some(c)) => Hit {
                    // Delta chunks have no base id. u64::MAX marks them
                    // so a caller cannot mistake one for a catalog id and
                    // try to inflate it from the container.
                    chunk_id: u64::MAX,
                    path: c.path.clone(),
                    line_start: c.line_start,
                    line_end: c.line_end,
                    score,
                    token_estimate: c.token_estimate,
                    text: c.text.clone(),
                },
                (None, None) => continue,
            };

            if spent + hit.token_estimate > cfg.token_budget {
                dropped += 1;
                continue;
            }
            if seen
                .iter()
                .any(|(p, s, e)| *p == hit.path && hit.line_start <= *e && hit.line_end >= *s)
            {
                continue;
            }

            seen.push((hit.path.clone(), hit.line_start, hit.line_end));
            spent += hit.token_estimate;
            hits.push(hit);
        }

        let gist = self.gist();
        Ok(PageFaultResult {
            hits,
            best_score,
            cutoff,
            gist_score: cosine(query, &gist),
            dropped_to_budget: dropped,
        })
    }
}
