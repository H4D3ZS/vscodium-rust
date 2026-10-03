//! Top-Level Tartarus MoE Streaming & Speculative Inference Engine.
//!
//! Orchestrates the multi-tier memory hierarchy, asynchronous prefetch streamer,
//! dynamic VRAM slot cache, speculative decoding loop, and 2026 CRS verification engine.
//!
//! 100% Pure Rust, sovereign, offline-first, and multi-platform.

use crate::engine::tartarus::backend::{auto_detect_backend, BackendKind, DeviceMemoryBackend, VramStatus};
use crate::engine::tartarus::cache::{CacheStats, ExpertSlotCache};
use crate::engine::tartarus::geometry::ModelGeometry;
use crate::engine::tartarus::profile::ExpertProfile;
use crate::engine::tartarus::speculative::{DrafterKind, SpeculativeMetrics, SpeculativeVerifier};
use crate::engine::tartarus::streamer::{ExpertStreamer, StreamerStats};
use crate::engine::tartarus::verification::{
    CanonicalCrashSignature, CrashDeduplicator, FaultClass, NormalizedFrame, SelfCorrectionManager,
};
use anyhow::{Context, Result};
use std::sync::Arc;

/// Comprehensive telemetry report from the Tartarus engine.
#[derive(Debug, Clone)]
pub struct TartarusTelemetry {
    pub backend_name: &'static str,
    pub backend_kind: BackendKind,
    pub vram_status: VramStatus,
    pub cache_stats: CacheStats,
    pub streamer_stats: StreamerStats,
    pub speculative_metrics: SpeculativeMetrics,
    pub model_name: String,
    pub is_moe: bool,
    pub total_experts: usize,
    pub total_expert_gib: f64,
    pub unique_vulnerabilities_tracked: usize,
}

/// The top-level Tartarus pure Rust engine instance.
pub struct TartarusEngine {
    pub geometry: ModelGeometry,
    pub cache: Arc<ExpertSlotCache>,
    pub streamer: ExpertStreamer,
    pub speculative: SpeculativeVerifier,
    pub profile: Option<ExpertProfile>,
    pub deduplicator: CrashDeduplicator,
    pub self_correction: SelfCorrectionManager,
    pub reflex_model_path: Option<String>,
}

impl TartarusEngine {
    /// Initialize the Tartarus engine for a given model geometry and VRAM budget.
    pub fn new(
        geometry: ModelGeometry,
        vram_budget_gib: f64,
        drafter_kind: DrafterKind,
        custom_backend: Option<Box<dyn DeviceMemoryBackend>>,
    ) -> Result<Self> {
        let mut backend = custom_backend.unwrap_or_else(auto_detect_backend);
        let _vram_status = backend.probe_vram();

        // Calculate maximum slots that fit inside the requested VRAM budget
        let budget_bytes = (vram_budget_gib * 1024.0 * 1024.0 * 1024.0) as usize;
        let blob_bytes = geometry.expert_blob_bytes.max(1);
        let calculated_slots = budget_bytes / blob_bytes;

        // Cap slots to total model experts
        let num_slots = calculated_slots.min(geometry.total_experts()).max(geometry.num_layers);

        // Allocate device slot memory via the hardware backend
        let _handle = backend
            .allocate_slot_arena(num_slots, blob_bytes)
            .with_context(|| format!("Failed to allocate {} slots on {}", num_slots, backend.name()))?;

        // Instantiate the dynamic slot cache
        let cache = Arc::new(ExpertSlotCache::new(
            num_slots,
            geometry.num_layers,
            geometry.num_experts.max(1),
            blob_bytes,
        )?);

        // Instantiate the asynchronous prefetch streamer
        let streamer = ExpertStreamer::new(geometry.clone(), Arc::clone(&cache), backend);

        // Instantiate the speculative verifier (window size 5 tokens for optimal throughput)
        let speculative = SpeculativeVerifier::new(drafter_kind, 5);

        Ok(Self {
            geometry,
            cache,
            streamer,
            speculative,
            profile: None,
            deduplicator: CrashDeduplicator::new(),
            self_correction: SelfCorrectionManager::new(3),
            reflex_model_path: None,
        })
    }

    /// Binds the newly trained Tartarus Reflex 500MB model path and arms speculative window.
    pub fn bind_reflex_drafter(&mut self, drafter_model_path: &str) {
        self.reflex_model_path = Some(drafter_model_path.to_string());
        self.speculative.drafter_kind = DrafterKind::Student500Mb;
        self.speculative.draft_window_size = 5;
    }

    /// Evaluates a candidate finding against the deduplicator, returning (is_unique, signature_hash).
    pub fn evaluate_finding(
        &mut self,
        fault_class: FaultClass,
        top_frames: &[NormalizedFrame],
        payload: &[u8],
        description: &str,
    ) -> (bool, u64) {
        let signature = CanonicalCrashSignature::compute(&fault_class, top_frames);
        self.deduplicator.register_or_dedup(signature, payload, description)
    }

    /// Load an offline empirical activation profile and pre-fill VRAM slots.
    pub fn load_profile(&mut self, profile: ExpertProfile) -> usize {
        let admitted = self.cache.populate_from_profile(&profile);
        self.profile = Some(profile);
        admitted
    }

    /// Execute a speculative decoding step for the current generation sequence.
    pub fn step_speculative(
        &mut self,
        context: &[u32],
        simulated_target_predictions: &[u32],
    ) -> Vec<u32> {
        let drafts = self.speculative.draft_tokens(context, 5);
        let result = self.speculative.verify_step(&drafts, simulated_target_predictions);

        let mut produced = result.accepted_tokens;
        produced.push(result.final_token);
        produced
    }

    /// Perform a layer forward pass, splitting active experts between GPU slots and CPU RAM.
    pub fn forward_layer(
        &mut self,
        layer: usize,
        active_experts: &[usize],
        input: &[f32],
        output: &mut [f32],
    ) -> Result<()> {
        let _ = self.streamer.prefetch_next_layer(layer + 1, active_experts);
        self.streamer
            .compute_layer_moe(layer, active_experts, input, output)
    }

    /// Produce a comprehensive live telemetry report.
    pub fn telemetry(&self) -> TartarusTelemetry {
        TartarusTelemetry {
            backend_name: self.streamer.backend.name(),
            backend_kind: self.streamer.backend.kind(),
            vram_status: self.streamer.backend.probe_vram(),
            cache_stats: self.cache.stats(),
            streamer_stats: self.streamer.stats(),
            speculative_metrics: self.speculative.metrics(),
            model_name: self.geometry.model_name.clone(),
            is_moe: self.geometry.is_moe(),
            total_experts: self.geometry.total_experts(),
            total_expert_gib: self.geometry.total_expert_gib(),
            unique_vulnerabilities_tracked: self.deduplicator.total_unique_findings(),
        }
    }
}
