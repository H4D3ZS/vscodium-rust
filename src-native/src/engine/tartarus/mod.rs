//! Tartarus: Pure Rust Multi-Platform MoE Tiered Streaming & Speculative Inference Engine.
//!
//! Conceptually referencing Strata's tiered architecture without C++/CUDA lock-in,
//! engineered from scratch in pure Rust for AMD ROCm/HIP, Apple Metal, and CPU platforms.

pub mod backend;
pub mod cache;
pub mod geometry;
pub mod harness;
pub mod profile;
pub mod speculative;
pub mod streamer;
pub mod triage;
pub mod verification;

pub use backend::{
    auto_detect_backend, AmdRocmHipBackend, AppleMetalBackend, BackendKind, CpuRayonBackend,
    DeviceMemoryBackend, DeviceMemoryHandle, VramStatus,
};
pub use cache::{CacheStats, ExpertSlotCache, NOT_RESIDENT};
pub use geometry::ModelGeometry;
pub use harness::{TartarusEngine, TartarusTelemetry};
pub use profile::{ExpertProfile, LayerExpertId, MAGIC_STRP, MAGIC_STRX, MAGIC_TARX};
pub use speculative::{
    DrafterKind, SpeculativeMetrics, SpeculativeStepResult, SpeculativeVerifier, TeacherKind,
};
pub use streamer::{ExpertStreamer, MemoryTier, StreamerStats};
pub use triage::{
    DeltaDebuggingMinimizer, DynamicAnalysisDispatcher, HarnessGenerator, HarnessSpec,
    PageBreakHarnessGenerator,
};
pub use verification::{
    CanonicalCrashSignature, CrashDeduplicator, CweTaxonomy, CvssReassessment,
    DeterministicProofArtifact, DifferentialStatus, DifferentialValidator,
    FaultClass, FindingRecord, MitreAttckMapping, NormalizedFrame,
    PageBreakProofType, SecOpsAdvisory, SelfCorrectionManager,
};
