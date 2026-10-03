//! Model geometry and structural specifications for MoE and Dense architectures.
//!
//! Defines the layer count, expert topology, activation dimensions, and
//! memory footprints for target architectures such as Qwen3.8-Flash-Next,
//! Qwen3.8-Coder, Qwen3.6-35B-A3B-Escha, and the 500MB Qwen2.5-Coder drafter.

use serde::{Deserialize, Serialize};

/// Architecture configuration and geometry parameters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelGeometry {
    /// Friendly architecture/model name
    pub model_name: String,
    /// Total number of transformer layers in the model
    pub num_layers: usize,
    /// Total number of MoE experts per layer (0 if dense model)
    pub num_experts: usize,
    /// Number of active experts routed per token (top-k)
    pub active_experts: usize,
    /// Hidden dimension of the embedding / residual stream
    pub hidden_dim: usize,
    /// Intermediate FFN / MoE expert dimension
    pub intermediate_dim: usize,
    /// Byte size of each individual expert blob (quantized weights + scales)
    pub expert_blob_bytes: usize,
    /// Vocabulary size
    pub vocab_size: usize,
    /// Context window limit
    pub context_length: usize,
}

impl ModelGeometry {
    /// Creates a custom geometry specification.
    pub fn new(
        model_name: impl Into<String>,
        num_layers: usize,
        num_experts: usize,
        active_experts: usize,
        hidden_dim: usize,
        intermediate_dim: usize,
        expert_blob_bytes: usize,
        vocab_size: usize,
        context_length: usize,
    ) -> Self {
        Self {
            model_name: model_name.into(),
            num_layers,
            num_experts,
            active_experts,
            hidden_dim,
            intermediate_dim,
            expert_blob_bytes,
            vocab_size,
            context_length,
        }
    }

    /// Whether this geometry represents an MoE model.
    pub fn is_moe(&self) -> bool {
        self.num_experts > 1 && self.active_experts > 0
    }

    /// Total number of MoE experts across all layers.
    pub fn total_experts(&self) -> usize {
        self.num_layers * self.num_experts
    }

    /// Total size in bytes of all MoE experts in RAM.
    pub fn total_expert_bytes(&self) -> usize {
        self.total_experts() * self.expert_blob_bytes
    }

    /// Total expert size formatted in Gigabytes.
    pub fn total_expert_gib(&self) -> f64 {
        self.total_expert_bytes() as f64 / (1024.0 * 1024.0 * 1024.0)
    }

    /// Preset geometry for Qwen3.8-Flash-Next (full 24,576 experts).
    pub fn qwen3_8_flash_next() -> Self {
        Self {
            model_name: "Qwen3.8-Flash-Next".to_string(),
            num_layers: 48,
            num_experts: 512,
            active_experts: 10,
            hidden_dim: 4096,
            intermediate_dim: 2048,
            expert_blob_bytes: 1_474_560, // ~1.4 MiB per expert blob (IQ2_XS / Q2_0)
            vocab_size: 152064,
            context_length: 262144,
        }
    }

    /// Preset geometry for Qwen3.8-Flash-Next Coder (pruned to 256 experts per layer).
    pub fn qwen3_8_coder() -> Self {
        Self {
            model_name: "Qwen3.8-Flash-Next-Coder".to_string(),
            num_layers: 48,
            num_experts: 256,
            active_experts: 10,
            hidden_dim: 4096,
            intermediate_dim: 2048,
            expert_blob_bytes: 1_474_560,
            vocab_size: 152064,
            context_length: 262144,
        }
    }

    /// Preset geometry for Qwen3.6-35B-A3B-Escha (12.2 GB local tier).
    pub fn qwen3_6_35b_escha() -> Self {
        Self {
            model_name: "Qwen3.6-35B-A3B-Escha".to_string(),
            num_layers: 32,
            num_experts: 64,
            active_experts: 8,
            hidden_dim: 5120,
            intermediate_dim: 2560,
            expert_blob_bytes: 5_898_240, // ~5.6 MiB per expert
            vocab_size: 152064,
            context_length: 131072,
        }
    }

    /// Preset geometry for the 500MB Student Drafter (`Qwen2.5-Coder-0.5B-Abliterated`).
    /// Dense, ultra-fast reflex model designed for speculative drafting and quick completions.
    pub fn qwen2_5_coder_0_5b_drafter() -> Self {
        Self {
            model_name: "Qwen2.5-Coder-0.5B-Abliterated-Drafter".to_string(),
            num_layers: 24,
            num_experts: 0, // Dense model
            active_experts: 0,
            hidden_dim: 896,
            intermediate_dim: 4864,
            expert_blob_bytes: 0,
            vocab_size: 151936,
            context_length: 32768,
        }
    }

    /// Preset geometry for DavidAU Qwen3.8-27B-TURBO-Fable-Cold-Fusion-735-882-Heretic-Uncensored (MTP).
    /// Frontier 27B teacher model with 735 ARC-C, MTP draft heads, and fast uncensored coding.
    pub fn qwen3_8_27b_turbo_fable() -> Self {
        Self {
            model_name: "Qwen3.8-27B-TURBO-Fable-Cold-Fusion-735-882-Heretic-Uncensored-NEO-CODER-MAX-MTP".to_string(),
            num_layers: 64,
            num_experts: 0,
            active_experts: 0,
            hidden_dim: 5120,
            intermediate_dim: 27648,
            expert_blob_bytes: 0,
            vocab_size: 152064,
            context_length: 131072,
        }
    }

    /// Preset geometry for CyberPal2.0-20B Threat Management & SecOps Teacher.
    /// Specialized 20B cybersecurity teacher with SecKnowledge 2.0 and ATT&CK / CWE grounding.
    pub fn cyberpal_2_0_20b() -> Self {
        Self {
            model_name: "CyberPal2.0-20B-Threat-Management-SecOps".to_string(),
            num_layers: 48,
            num_experts: 0,
            active_experts: 0,
            hidden_dim: 5120,
            intermediate_dim: 20480,
            expert_blob_bytes: 0,
            vocab_size: 152064,
            context_length: 131072,
        }
    }
}
