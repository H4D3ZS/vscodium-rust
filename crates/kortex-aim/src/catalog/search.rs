//! Dense search, path scoping and payload pinning on an open [`Catalog`].

use super::*;

impl Catalog {
    /// Search the index and return `(score, chunk_id)` pairs, best
    /// first. No inflation happens here.
    pub fn search(&self, query: &[f32], k: usize) -> Result<Vec<(f32, u64)>, AimError> {
        if query.len() != self.dim() {
            return Err(AimError::DimMismatch {
                catalog: self.dim(),
                got: query.len(),
            });
        }
        if self.records.is_empty() || k == 0 {
            return Ok(Vec::new());
        }
        // IVF fast path: probe the nearest partitions and restrict the SIMD
        // scan to their ids (sublinear). n_probe = sqrt(n_partitions) balances
        // recall vs. work; override with KORTEX_IVF_NPROBE. Falls through to a
        // full scan when there is no IVF or the probe yields nothing.
        if let Some(ivf) = &self.ivf {
            let n_probe = std::env::var("KORTEX_IVF_NPROBE")
                .ok()
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or_else(|| (ivf.n_partitions() as f64).sqrt().ceil() as usize);
            let allow = ivf.probe(query, n_probe);
            if !allow.is_empty() {
                let (scores, ids) = self
                    .index
                    .search_with_allowlist(query, k.min(allow.len()), Some(&allow))
                    .map_err(|e| AimError::Index(e.to_string()))?;
                return Ok(scores
                    .into_iter()
                    .zip(ids)
                    .filter(|(_, id)| self.id_to_idx.contains_key(id))
                    .collect());
            }
        }
        let (scores, ids) = self.index.search(query, k.min(self.records.len()));
        Ok(scores
            .into_iter()
            .zip(ids)
            // turbovec pads the result set when k exceeds what a query
            // can fill; those slots carry ids that are not in the map.
            .filter(|(s, id)| s.is_finite() && self.id_to_idx.contains_key(id))
            .collect())
    }

    /// Paths present in the catalog.
    pub fn paths(&self) -> impl Iterator<Item = &str> {
        self.path_to_chunks.keys().map(|s| s.as_str())
    }

    /// Chunk ids belonging to any path containing one of `substrings`.
    ///
    /// Substring rather than exact match because a query mentions
    /// `apple_mbox.c` while the catalog stores `hw/misc/apple_mbox.c`.
    pub fn chunks_matching_paths(&self, substrings: &[&str]) -> Vec<u64> {
        let mut ids = Vec::new();
        for (path, chunk_ids) in &self.path_to_chunks {
            if substrings.iter().any(|s| !s.is_empty() && path.contains(s)) {
                ids.extend_from_slice(chunk_ids);
            }
        }
        ids.sort_unstable();
        ids
    }

    /// Search restricted to `allowed` chunk ids.
    ///
    /// turbovec's allowlist path *panics* on an empty list or an unknown
    /// id, so both are filtered out here rather than trusted — a caller
    /// deriving ids from user input must not be able to abort the
    /// process.
    pub fn search_scoped(
        &self,
        query: &[f32],
        k: usize,
        allowed: &[u64],
    ) -> Result<Vec<(f32, u64)>, AimError> {
        if query.len() != self.dim() {
            return Err(AimError::DimMismatch {
                catalog: self.dim(),
                got: query.len(),
            });
        }
        let allowed: Vec<u64> = allowed
            .iter()
            .copied()
            .filter(|id| self.id_to_idx.contains_key(id))
            .collect();
        if allowed.is_empty() || k == 0 {
            return Ok(Vec::new());
        }

        let k = k.min(allowed.len());
        let (scores, ids) = self
            .index
            .search_with_allowlist(query, k, Some(&allowed))
            .map_err(|e| AimError::Index(e.to_string()))?;
        Ok(scores
            .into_iter()
            .zip(ids)
            .filter(|(s, id)| s.is_finite() && self.id_to_idx.contains_key(id))
            .collect())
    }

    /// Lock the payload pages of `chunk_ids` into physical RAM, spending
    /// at most `budget_bytes`.
    ///
    /// This is the Colibri "routing heat" idea applied to a code
    /// catalog: the chunks an agent keeps retrieving are the ones that
    /// must never take a disk fault. Best-effort — see
    /// [`crate::heat::lock_region`] for why a refusal is not an error.
    pub fn pin_chunks(&self, chunk_ids: &[u64], budget_bytes: usize) -> crate::heat::PinReport {
        let mut report = crate::heat::PinReport {
            requested: chunk_ids.len(),
            ..Default::default()
        };

        for &id in chunk_ids {
            let Ok(rec) = self.record(id) else {
                report.failures.push(format!("chunk {id} is not in this catalog"));
                continue;
            };
            let len = rec.payload_len as usize;
            if report.pinned_bytes + len > budget_bytes {
                break;
            }
            let start = self.header.payload_off as usize + rec.payload_off as usize;

            // Safety: `start .. start + len` was bounds-checked against
            // the payload section in `open`, and `self.mmap` outlives
            // this borrow.
            let locked = unsafe { crate::heat::lock_region(self.mmap[start..].as_ptr(), len) };
            match locked {
                Ok(bytes) => {
                    report.pinned += 1;
                    report.pinned_bytes += bytes;
                }
                Err(msg) => {
                    // One quota error means every later call fails the
                    // same way; recording it once and stopping beats
                    // thousands of identical strings.
                    report.failures.push(msg);
                    break;
                }
            }
        }

        report
    }
}
