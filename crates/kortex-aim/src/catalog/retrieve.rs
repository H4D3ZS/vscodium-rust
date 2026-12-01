//! Retrieval policy and the page-fault paths (dense, hybrid, scoped).

use super::lexical::{bm25_rank, bm25_tokenize, chunk_defines};
use super::*;

/// How aggressively to retrieve.
#[derive(Debug, Clone, Copy)]
pub struct RetrievalConfig {
    /// Absolute cosine floor. Chunks below this never qualify, however
    /// good they look relative to the rest.
    ///
    /// Keep this low. It exists to reject "the corpus contains nothing
    /// about this", not to rank. The real selectivity comes from
    /// [`Self::relative_floor`].
    ///
    /// Note this is a *cosine*, not the 0.85 attention-activation
    /// threshold from the design notes — different quantity, different
    /// scale.
    pub fault_threshold: f32,

    /// Fraction of the best score a chunk must reach to qualify.
    ///
    /// This is the load-bearing gate, because absolute cosine magnitude
    /// tracks *query length*, not relevance: on a 243k-chunk corpus the
    /// same relevant chunk scores ~0.08 against a three-word query and
    /// ~0.33 against a nine-word one. A fixed absolute threshold tuned
    /// for one shape silently retrieves nothing for the other. Gating on
    /// a fraction of the best score is scale-free, so one setting works
    /// for both.
    ///
    /// 1.0 keeps only ties with the best hit; 0.0 disables the relative
    /// gate and falls back to the absolute floor alone.
    pub relative_floor: f32,
    /// How many candidates to pull from the index before budgeting.
    pub candidates: usize,
    /// Hard cap on chunks injected into one prompt.
    pub max_chunks: usize,
    /// Hard cap on estimated tokens injected into one prompt. This is
    /// the number that keeps retrieval from re-inflating the context it
    /// exists to shrink.
    pub token_budget: u32,
}

impl Default for RetrievalConfig {
    fn default() -> Self {
        Self {
            fault_threshold: 0.05,
            relative_floor: 0.6,
            candidates: 48,
            max_chunks: 8,
            token_budget: 6000,
        }
    }
}

/// One retrieved chunk, with its source text inflated.
#[derive(Debug, Clone)]
pub struct Hit {
    pub chunk_id: u64,
    pub path: String,
    pub line_start: u32,
    pub line_end: u32,
    /// Cosine similarity against the query, as estimated by turbovec.
    pub score: f32,
    pub token_estimate: u32,
    pub text: String,
}

/// Outcome of a retrieval attempt.
#[derive(Debug, Clone)]
pub struct PageFaultResult {
    /// Chunks that cleared the threshold and fit the budget, best first.
    pub hits: Vec<Hit>,
    /// Best score seen, threshold or not. Useful for tuning and for
    /// logging why nothing was injected.
    pub best_score: f32,
    /// The score a chunk actually had to beat, after combining the
    /// absolute floor with the relative one. Reported so a "why did
    /// nothing come back" question has a direct answer.
    pub cutoff: f32,
    /// Cosine of the query against the corpus centroid.
    pub gist_score: f32,
    /// Candidates that cleared the threshold but were dropped by the
    /// chunk or token budget.
    pub dropped_to_budget: usize,
}

impl PageFaultResult {
    /// True when at least one chunk is worth injecting.
    pub fn faulted(&self) -> bool {
        !self.hits.is_empty()
    }

    /// Sum of the token estimates actually being injected.
    pub fn injected_tokens(&self) -> u32 {
        self.hits.iter().map(|h| h.token_estimate).sum()
    }

    /// Render the hits as a prompt block with path and line citations.
    ///
    /// Citations are not decoration: without them the model cannot tell
    /// the injected excerpt from the user's own pasted code, and cannot
    /// refer to a location in its answer.
    pub fn render_context(&self) -> String {
        if self.hits.is_empty() {
            return String::new();
        }
        let mut out = String::with_capacity(self.injected_tokens() as usize * 4);
        out.push_str(
            "[KORTEX-AIM] Retrieved workspace context. These excerpts were selected by \
             similarity to the request; line numbers are exact. Cite them as path:line when \
             you refer to them, and say so if the excerpt you need is not here.\n",
        );
        for h in &self.hits {
            out.push_str(&format!(
                "\n--- {}:{}-{} (similarity {:.3}) ---\n{}\n",
                h.path, h.line_start, h.line_end, h.score, h.text
            ));
        }
        out.push_str("\n[KORTEX-AIM] End of retrieved context.\n");
        out
    }
}

const LEX_WEIGHT: f32 = 1.5;
// A lexical-only chunk (semantic missed it) is admitted only when
// its RAW BM25 clears this bar — i.e. it matched a RARE query term
// (an identifier like `KVTYPE` ~4.0), not one incidental common
// word (e.g. "recipe" ~1.7 in an off-topic query). Heuristic and
// mildly corpus-scale sensitive; Stage 2's symbol graph replaces it
// with exact structure. Semantic relevance still admits on its own.
const LEX_GATE_BM25: f32 = 2.5;
// Structural boost: a chunk that DEFINES a queried symbol beats one
// that merely uses it (e.g. `KVTYPE=...` at the definition site over
// `-ctk "$KVTYPE"` usages). Large enough to reorder within a file.
const DEF_BOOST: f32 = 1.0;

impl Catalog {
    /// Full retrieval: search, gate on the threshold, spend the budget
    /// best-first, and inflate only what survives.
    pub fn page_fault(
        &self,
        query: &[f32],
        cfg: &RetrievalConfig,
    ) -> Result<PageFaultResult, AimError> {
        self.page_fault_inner(query, cfg, None)
    }

    /// Every chunk that *defines* `symbol` (declaration keyword before it,
    /// or an assignment/typed field). The structural half of Stage 2/3,
    /// exposed for the agentic `find_definition` tool. Exact, no embedding.
    pub fn find_definitions(&self, symbol: &str) -> Result<Vec<Hit>, AimError> {
        let sym = symbol.to_lowercase();
        let mut hits = Vec::new();
        for rec in &self.records {
            let text = self.inflate(rec.id)?;
            if chunk_defines(&text, &sym) {
                hits.push(Hit {
                    chunk_id: rec.id,
                    path: self.chunk_path(rec.id)?.to_string(),
                    line_start: rec.line_start,
                    line_end: rec.line_end,
                    score: 1.0,
                    token_estimate: rec.token_estimate,
                    text,
                });
            }
        }
        Ok(hits)
    }

    /// Hybrid retrieval: fuse the dense/semantic ranking with a lexical
    /// (exact-token) ranking via reciprocal-rank fusion. This is the fix
    /// for the case a pure-semantic search misses an exact-symbol query
    /// ("what is KVTYPE set to") that lexical matching nails.
    ///
    /// `lex` is a lexical embedder (a `HashEmbedder`); every chunk's text
    /// is scored against it — cheap at kortex catalog sizes (precompute a
    /// lexical index for very large corpora; that is Stage 1.5). A chunk is
    /// kept only if EITHER channel clears the absolute floor, so an
    /// off-topic query still yields no hits and the gate is preserved.
    pub fn hybrid_fault(
        &self,
        query_text: &str,
        sem_vec: &[f32],
        cfg: &RetrievalConfig,
    ) -> Result<PageFaultResult, AimError> {
        use std::collections::{HashMap, HashSet};

        // Channel 1 — semantic (the existing dense search).
        let sem = self.search(sem_vec, cfg.candidates)?;
        let sem_score: HashMap<u64, f32> = sem.iter().map(|(s, id)| (*id, *s)).collect();
        let sem_ranking: Vec<u64> = sem.iter().map(|(_, id)| *id).collect();
        // Same scale-free semantic gate as page_fault: a fraction of the
        // best score, never below the absolute floor. Keeps the dense
        // channel from admitting weakly-similar chunks on an off-topic query.
        let sem_best = sem.first().map(|(s, _)| *s).unwrap_or(0.0);
        let sem_cutoff = cfg
            .fault_threshold
            .max(sem_best * cfg.relative_floor.clamp(0.0, 1.0));

        // Channel 2 — lexical BM25 over every chunk's text. BM25's IDF term
        // heavily rewards RARE query tokens (an identifier like `KVTYPE`
        // that occurs in only one chunk) — exactly what a pure-cosine
        // lexical channel washes out. Inflating every chunk is cheap at
        // kortex sizes; precompute for very large corpora (Stage 1.5).
        let mut q_terms = bm25_tokenize(query_text);
        q_terms.sort();
        q_terms.dedup();
        // Stage-2 structural signal: which chunks DEFINE a query symbol
        // (vs merely mention it). Only identifier-ish terms (len >= 4) are
        // treated as symbols, so stopwords/keywords ("for", "type", "the")
        // do not trigger spurious definition boosts.
        let sym_terms: Vec<&str> =
            q_terms.iter().filter(|t| t.len() >= 4).map(|s| s.as_str()).collect();
        let mut def_ids: HashSet<u64> = HashSet::new();
        let mut chunk_toks: Vec<(u64, Vec<String>)> =
            Vec::with_capacity(self.records.len());
        for rec in &self.records {
            let text = self.inflate(rec.id)?;
            if !sym_terms.is_empty() && sym_terms.iter().any(|s| chunk_defines(&text, s)) {
                def_ids.insert(rec.id);
            }
            chunk_toks.push((rec.id, bm25_tokenize(&text)));
        }
        let lex_scored = bm25_rank(&q_terms, &chunk_toks);
        let lex_score: HashMap<u64, f32> =
            lex_scored.iter().map(|(s, id)| (*id, *s)).collect();
        let lex_ranking: Vec<u64> =
            lex_scored.iter().take(cfg.candidates).map(|(_, id)| *id).collect();

        // Fuse by NORMALIZED weighted sum. Semantic cosine is already in
        // [0,1]; lexical BM25 is normalized by the channel's own max so a
        // STRONG exact match (an identifier only one chunk contains) can
        // surface to the top even when semantic missed it entirely — the
        // whole point of hybrid. Plain rank-fusion (RRF) buries a
        // lexical-only hit because it over-rewards cross-channel agreement.
        // The lexical channel is trusted only when it actually matched
        // (max well above stopword noise), so an off-topic query where no
        // term hits cannot be amplified into false positives.
        let lex_max = lex_scored.first().map(|(s, _)| *s).unwrap_or(0.0);
        let lex_active = lex_max > 0.5;
        let lex_norm = |id: u64| -> f32 {
            if lex_active {
                lex_score.get(&id).copied().unwrap_or(0.0) / lex_max
            } else {
                0.0
            }
        };
        let mut ids: Vec<u64> = sem_ranking.clone();
        ids.extend(lex_ranking.iter().filter(|id| !sem_ranking.contains(id)));
        let mut fused: Vec<(u64, f32)> = ids
            .iter()
            .map(|id| {
                let s = sem_score.get(id).copied().unwrap_or(0.0);
                let d = if def_ids.contains(id) { DEF_BOOST } else { 0.0 };
                (*id, s + LEX_WEIGHT * lex_norm(*id) + d)
            })
            .collect();
        fused.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal).then(a.0.cmp(&b.0)));

        let gist_score = cosine(sem_vec, self.gist());
        let mut best_score = 0.0f32;
        let mut hits = Vec::new();
        let mut spent = 0u32;
        let mut dropped = 0usize;
        let mut seen_ranges: Vec<(String, u32, u32)> = Vec::new();

        for (id, fscore) in fused {
            // Gate: admit on genuine SEMANTIC relevance, OR a STRONG lexical
            // match (raw BM25 over the bar = a rare identifier). An
            // off-topic query sharing one incidental common word clears
            // neither and injects nothing.
            let sem_s = sem_score.get(&id).copied().unwrap_or(0.0);
            let lex_raw = lex_score.get(&id).copied().unwrap_or(0.0);
            // A structural definition of a queried symbol is always relevant.
            if sem_s < sem_cutoff && lex_raw < LEX_GATE_BM25 && !def_ids.contains(&id) {
                continue;
            }
            best_score = best_score.max(fscore);
            if hits.len() >= cfg.max_chunks {
                dropped += 1;
                continue;
            }
            let rec = self.record(id)?;
            if spent + rec.token_estimate > cfg.token_budget {
                dropped += 1;
                continue;
            }
            let path = self.chunk_path(id)?.to_string();
            if seen_ranges
                .iter()
                .any(|(p, s, e)| *p == path && rec.line_start <= *e && rec.line_end >= *s)
            {
                continue;
            }
            seen_ranges.push((path.clone(), rec.line_start, rec.line_end));
            spent += rec.token_estimate;
            hits.push(Hit {
                chunk_id: id,
                path,
                line_start: rec.line_start,
                line_end: rec.line_end,
                score: fscore,
                token_estimate: rec.token_estimate,
                text: self.inflate(id)?,
            });
        }

        Ok(PageFaultResult {
            hits,
            best_score,
            cutoff: cfg.fault_threshold,
            gist_score,
            dropped_to_budget: dropped,
        })
    }

    /// Retrieval restricted to chunks from paths matching `substrings`.
    ///
    /// When a request names a file, scoping to it skips the SIMD cost of
    /// scanning the rest of the corpus and stops a lexically similar
    /// chunk from another file outranking the right one.
    pub fn page_fault_scoped(
        &self,
        query: &[f32],
        cfg: &RetrievalConfig,
        path_substrings: &[&str],
    ) -> Result<PageFaultResult, AimError> {
        let allowed = self.chunks_matching_paths(path_substrings);
        if allowed.is_empty() {
            // Nothing matched the hint; a corpus-wide search beats
            // returning nothing.
            return self.page_fault(query, cfg);
        }
        self.page_fault_inner(query, cfg, Some(&allowed))
    }

    fn page_fault_inner(
        &self,
        query: &[f32],
        cfg: &RetrievalConfig,
        allowed: Option<&[u64]>,
    ) -> Result<PageFaultResult, AimError> {
        let gist_score = cosine(query, self.gist());
        let candidates = match allowed {
            Some(ids) => self.search_scoped(query, cfg.candidates, ids)?,
            None => self.search(query, cfg.candidates)?,
        };
        let best_score = candidates.first().map(|(s, _)| *s).unwrap_or(0.0);
        // Scale-free gate: a fraction of the best score, but never below
        // the absolute floor. `relative_floor` is clamped because a
        // negative value would admit everything and a value above 1
        // would reject even the best hit.
        let cutoff = cfg
            .fault_threshold
            .max(best_score * cfg.relative_floor.clamp(0.0, 1.0));

        let mut hits = Vec::new();
        let mut spent = 0u32;
        let mut dropped = 0usize;
        let mut seen_ranges: Vec<(String, u32, u32)> = Vec::new();

        for (score, id) in candidates {
            if score < cutoff {
                // Candidates are sorted, so nothing further can qualify.
                break;
            }
            if hits.len() >= cfg.max_chunks {
                dropped += 1;
                continue;
            }

            let rec = self.record(id)?;
            if spent + rec.token_estimate > cfg.token_budget {
                dropped += 1;
                continue;
            }

            let path = self.chunk_path(id)?.to_string();
            // Chunks overlap by design, so adjacent windows of one file
            // can both hit. Injecting both wastes budget on duplicated
            // lines.
            if seen_ranges.iter().any(|(p, s, e)| {
                *p == path && rec.line_start <= *e && rec.line_end >= *s
            }) {
                continue;
            }
            seen_ranges.push((path.clone(), rec.line_start, rec.line_end));

            spent += rec.token_estimate;
            hits.push(Hit {
                chunk_id: id,
                path,
                line_start: rec.line_start,
                line_end: rec.line_end,
                score,
                token_estimate: rec.token_estimate,
                text: self.inflate(id)?,
            });
        }

        Ok(PageFaultResult {
            hits,
            best_score,
            cutoff,
            gist_score,
            dropped_to_budget: dropped,
        })
    }
}
