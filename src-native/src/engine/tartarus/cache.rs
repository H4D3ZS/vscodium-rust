//! Dynamic Expert Slot Cache & Residency Table for Tartarus.
//!
//! Manages GPU/VRAM resident slots for high-frequency MoE experts.
//!
//! Incorporates the core architectural principles:
//! - **Per-layer equitable slot quotas**: Each layer receives a dedicated slot
//!   range `[l * q, (l + 1) * q)` to prevent Position 0 from monopolizing the cache.
//! - **O(1) Lock-Free / Atomic Residency Lookup**: Maps `(layer, expert)` directly to slot index.
//! - **Dynamic Promotion & Hit Statistics**: Tracks empirical cache hits, misses, and PCIe transfers saved.

use crate::engine::tartarus::profile::ExpertProfile;
use anyhow::{bail, Result};
use std::sync::atomic::{AtomicI32, AtomicU64, Ordering};

/// Marker indicating an expert is not currently resident in VRAM.
pub const NOT_RESIDENT: i32 = -1;

/// Cache performance and residency statistics.
#[derive(Debug, Clone, Default)]
pub struct CacheStats {
    pub total_slots: usize,
    pub admitted_slots: usize,
    pub hits: u64,
    pub misses: u64,
    pub hit_rate_pct: f64,
    pub vram_used_bytes: usize,
    pub vram_used_gib: f64,
    pub pcie_bytes_saved: u64,
}

/// Dynamic slot cache for MoE expert weights in device memory.
pub struct ExpertSlotCache {
    /// Total number of slots allocated in device memory
    num_slots: usize,
    /// Total number of model layers
    num_layers: usize,
    /// Number of experts per layer
    num_experts: usize,
    /// Byte size of each individual expert blob
    blob_bytes: usize,
    /// Flat residency table: size `num_layers * num_experts`.
    /// Stores the slot index `0..num_slots-1`, or `NOT_RESIDENT` (-1).
    residency: Vec<AtomicI32>,
    /// Per-layer slot allocation cursor: tracks the next free slot index for layer `l`.
    layer_cursors: Vec<AtomicI32>,
    /// Global admitted slot counter
    admitted_count: AtomicU64,
    /// Cumulative hits counter
    hits_count: AtomicU64,
    /// Cumulative misses counter
    misses_count: AtomicU64,
}

impl ExpertSlotCache {
    /// Allocate a new slot cache with strict geometry and memory bounds checks.
    pub fn new(
        num_slots: usize,
        num_layers: usize,
        num_experts: usize,
        blob_bytes: usize,
    ) -> Result<Self> {
        if num_slots == 0 {
            bail!("ExpertSlotCache: num_slots must be greater than 0");
        }
        if num_layers == 0 || num_experts == 0 || blob_bytes == 0 {
            bail!("ExpertSlotCache: num_layers, num_experts, and blob_bytes must all be positive");
        }

        let total_experts = num_layers * num_experts;
        let mut residency = Vec::with_capacity(total_experts);
        for _ in 0..total_experts {
            residency.push(AtomicI32::new(NOT_RESIDENT));
        }

        // Initialize per-layer cursors to the beginning of each layer's slot quota
        let q = (num_slots / num_layers).max(1);
        let mut layer_cursors = Vec::with_capacity(num_layers);
        for l in 0..num_layers {
            let lo = (l * q).min(num_slots) as i32;
            layer_cursors.push(AtomicI32::new(lo));
        }

        Ok(Self {
            num_slots,
            num_layers,
            num_experts,
            blob_bytes,
            residency,
            layer_cursors,
            admitted_count: AtomicU64::new(0),
            hits_count: AtomicU64::new(0),
            misses_count: AtomicU64::new(0),
        })
    }

    /// Calculate the allocated slot range `[lo, hi)` for a given layer `l`.
    /// The final layer absorbs any remaining slots from integer division so
    /// no device memory slot is left unassigned.
    pub fn layer_slot_range(&self, layer: usize) -> (usize, usize) {
        if layer >= self.num_layers {
            return (0, 0);
        }
        let q = self.num_slots / self.num_layers;
        let lo = layer * q;
        let hi = if layer == self.num_layers - 1 {
            self.num_slots
        } else {
            (layer + 1) * q
        };
        (lo, hi)
    }

    /// Fast $O(1)$ query: returns the VRAM slot index for `(layer, expert)` if resident,
    /// or `None` if the expert is cold (in Host RAM / SSD).
    #[inline]
    pub fn slot_of(&self, layer: usize, expert: usize) -> Option<usize> {
        if layer >= self.num_layers || expert >= self.num_experts {
            return None;
        }
        let idx = layer * self.num_experts + expert;
        let slot = self.residency[idx].load(Ordering::Acquire);
        if slot >= 0 && (slot as usize) < self.num_slots {
            self.hits_count.fetch_add(1, Ordering::Relaxed);
            Some(slot as usize)
        } else {
            self.misses_count.fetch_add(1, Ordering::Relaxed);
            None
        }
    }

    /// Read-only inspection without bumping hit/miss counters.
    #[inline]
    pub fn peek_slot(&self, layer: usize, expert: usize) -> Option<usize> {
        if layer >= self.num_layers || expert >= self.num_experts {
            return None;
        }
        let idx = layer * self.num_experts + expert;
        let slot = self.residency[idx].load(Ordering::Acquire);
        if slot >= 0 && (slot as usize) < self.num_slots {
            Some(slot as usize)
        } else {
            None
        }
    }

    /// Attempts to admit an expert into its layer's slot quota.
    pub fn admit(&self, layer: usize, expert: usize) -> Option<usize> {
        if layer >= self.num_layers || expert >= self.num_experts {
            return None;
        }

        let flat_idx = layer * self.num_experts + expert;

        let existing = self.residency[flat_idx].load(Ordering::Acquire);
        if existing >= 0 {
            return Some(existing as usize);
        }

        let (_lo, hi) = self.layer_slot_range(layer);
        let cursor = &self.layer_cursors[layer];

        loop {
            let current = cursor.load(Ordering::Acquire);
            if current >= hi as i32 {
                return None;
            }

            let next = current + 1;
            if cursor.compare_exchange_weak(current, next, Ordering::SeqCst, Ordering::Relaxed).is_ok() {
                self.residency[flat_idx].store(current, Ordering::Release);
                self.admitted_count.fetch_add(1, Ordering::Relaxed);
                return Some(current as usize);
            }
        }
    }

    /// Pre-populates the cache using an offline empirical `ExpertProfile`.
    pub fn populate_from_profile(&self, profile: &ExpertProfile) -> usize {
        let mut admitted = 0;
        for pair in &profile.ranked {
            if self.admit(pair.layer, pair.expert).is_some() {
                admitted += 1;
            }
        }
        admitted
    }

    /// Retrieve live operational statistics of the expert cache.
    pub fn stats(&self) -> CacheStats {
        let hits = self.hits_count.load(Ordering::Relaxed);
        let misses = self.misses_count.load(Ordering::Relaxed);
        let total_queries = hits + misses;
        let hit_rate_pct = if total_queries > 0 {
            (hits as f64 / total_queries as f64) * 100.0
        } else {
            0.0
        };

        let admitted = self.admitted_count.load(Ordering::Relaxed) as usize;
        let vram_used_bytes = admitted * self.blob_bytes;
        let vram_used_gib = vram_used_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
        let pcie_bytes_saved = hits * (self.blob_bytes as u64);

        CacheStats {
            total_slots: self.num_slots,
            admitted_slots: admitted,
            hits,
            misses,
            hit_rate_pct,
            vram_used_bytes,
            vram_used_gib,
            pcie_bytes_saved,
        }
    }

    /// Clears the cache residency table, resetting all slots to cold state.
    pub fn clear(&self) {
        let q = (self.num_slots / self.num_layers).max(1);
        for l in 0..self.num_layers {
            let lo = (l * q).min(self.num_slots) as i32;
            self.layer_cursors[l].store(lo, Ordering::Release);
        }
        for cell in &self.residency {
            cell.store(NOT_RESIDENT, Ordering::Release);
        }
        self.admitted_count.store(0, Ordering::Release);
        self.hits_count.store(0, Ordering::Release);
        self.misses_count.store(0, Ordering::Release);
    }
}
