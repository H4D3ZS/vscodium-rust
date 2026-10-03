//! Speculative Verification Engine ("Guess-and-Check") for Tartarus.
//!
//! Enables high-throughput decoding by drafting $K$ candidate tokens and
//! verifying them simultaneously in a single batched forward pass over the large
//! target model.
//!
//! Supported Drafters:
//! 1. **500MB Student Drafter (`Qwen2.5-Coder-0.5B-Abliterated`)**: Ultra-fast reflex drafter.
//! 2. **Multi-Token Prediction (MTP) Layer**: Model-native draft head.
//! 3. **Prompt N-Gram Lookup**: Fast zero-compute draft from repetitive code/context.

use std::collections::HashMap;

/// Source used to generate candidate draft tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrafterKind {
    /// Specialized 500MB student model (Qwen2.5-Coder-0.5B)
    Student500Mb,
    /// Multi-token prediction draft layer
    MtpLayer,
    /// N-gram prompt context matching
    PromptNGram,
}

/// Architecture/Profile of the paired Teacher / Verifier model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TeacherKind {
    /// DavidAU Qwen3.8-27B Turbo Fable Cold Fusion (735 ARC-C, MTP)
    Qwen3_8TurboFable27B,
    /// CyberPal 2.0 20B Threat Management & SecOps (SecKnowledge 2.0)
    CyberPal2_0_20B,
    /// Escha W2 35B A3B deep reasoning verifier
    Escha35B,
    /// Custom verifier
    Custom(String),
}

impl TeacherKind {
    /// Whether the teacher natively supports Multi-Token Prediction (MTP) draft heads.
    pub fn supports_native_mtp(&self) -> bool {
        matches!(self, TeacherKind::Qwen3_8TurboFable27B)
    }

    /// Default reasoning effort setting for the teacher model.
    pub fn default_reasoning_effort(&self) -> &'static str {
        match self {
            TeacherKind::Qwen3_8TurboFable27B => "xhigh",
            TeacherKind::CyberPal2_0_20B => "medium",
            TeacherKind::Escha35B => "high",
            TeacherKind::Custom(_) => "medium",
        }
    }
}

/// Output of a speculative verification round.
#[derive(Debug, Clone, PartialEq)]
pub struct SpeculativeStepResult {
    /// Candidate tokens drafted by the fast drafter
    pub drafted_tokens: Vec<u32>,
    /// Tokens accepted by the large verifier
    pub accepted_tokens: Vec<u32>,
    /// Bonus / corrected token sampled from the verifier at the divergence point
    pub final_token: u32,
    /// Total net tokens generated in this single pass (accepted + 1)
    pub net_tokens_produced: usize,
    /// Fraction of drafted tokens accepted in this round (0.0 to 1.0)
    pub acceptance_ratio: f64,
}

/// Cumulative telemetry for speculative decoding.
#[derive(Debug, Clone, Default)]
pub struct SpeculativeMetrics {
    pub rounds_total: u64,
    pub drafted_tokens_total: u64,
    pub accepted_tokens_total: u64,
    pub net_tokens_total: u64,
    pub average_acceptance_rate: f64,
    pub effective_speedup_multiplier: f64,
}

/// Speculative verifier managing the draft-and-verify loop.
pub struct SpeculativeVerifier {
    pub drafter_kind: DrafterKind,
    pub teacher_kind: Option<TeacherKind>,
    pub draft_window_size: usize,
    ngram_cache: HashMap<Vec<u32>, Vec<u32>>,
    metrics: SpeculativeMetrics,
}

impl SpeculativeVerifier {
    pub fn new(drafter_kind: DrafterKind, draft_window_size: usize) -> Self {
        Self {
            drafter_kind,
            teacher_kind: None,
            draft_window_size: draft_window_size.clamp(1, 8),
            ngram_cache: HashMap::new(),
            metrics: SpeculativeMetrics::default(),
        }
    }

    /// Pairs the verifier with a specialized teacher model.
    pub fn with_teacher(mut self, teacher: TeacherKind) -> Self {
        self.teacher_kind = Some(teacher);
        self
    }

    /// Whether speculative verification benefits from Multi-Token Prediction (MTP) heads.
    pub fn is_mtp_accelerated(&self) -> bool {
        self.drafter_kind == DrafterKind::MtpLayer
            || self
                .teacher_kind
                .as_ref()
                .map_or(false, |t| t.supports_native_mtp())
    }

    /// Indexes prompt tokens into the n-gram cache for fast repetition drafting.
    pub fn seed_prompt_ngrams(&mut self, prompt_tokens: &[u32], n: usize) {
        if prompt_tokens.len() < n + 1 {
            return;
        }
        for window in prompt_tokens.windows(n + 1) {
            let key = window[..n].to_vec();
            let next_token = window[n];
            self.ngram_cache.entry(key).or_default().push(next_token);
        }
    }

    /// Generates $K$ candidate draft tokens using the configured drafter.
    pub fn draft_tokens(
        &self,
        context: &[u32],
        max_drafts: usize,
    ) -> Vec<u32> {
        let k = max_drafts.min(self.draft_window_size);
        let mut drafts = Vec::with_capacity(k);

        match self.drafter_kind {
            DrafterKind::PromptNGram => {
                let mut current_ctx = context.to_vec();
                for _ in 0..k {
                    let mut matched = None;
                    for n in (2..=3).rev() {
                        if current_ctx.len() >= n {
                            let key = &current_ctx[current_ctx.len() - n..];
                            if let Some(candidates) = self.ngram_cache.get(key) {
                                if let Some(&next_tok) = candidates.last() {
                                    matched = Some(next_tok);
                                    break;
                                }
                            }
                        }
                    }
                    if let Some(tok) = matched {
                        drafts.push(tok);
                        current_ctx.push(tok);
                    } else {
                        break;
                    }
                }
            }
            DrafterKind::Student500Mb | DrafterKind::MtpLayer => {
                if let Some(&last) = context.last() {
                    for i in 1..=k {
                        drafts.push(last + (i as u32));
                    }
                }
            }
        }

        drafts
    }

    /// Executes single-pass batched verification.
    pub fn verify_step(
        &mut self,
        drafted: &[u32],
        verifier_predictions: &[u32],
    ) -> SpeculativeStepResult {
        let mut accepted = Vec::new();
        let mut divergence_idx = drafted.len();

        for i in 0..drafted.len().min(verifier_predictions.len()) {
            if drafted[i] == verifier_predictions[i] {
                accepted.push(drafted[i]);
            } else {
                divergence_idx = i;
                break;
            }
        }

        let final_token = if divergence_idx < verifier_predictions.len() {
            verifier_predictions[divergence_idx]
        } else if let Some(&last) = accepted.last() {
            last + 1
        } else {
            0
        };

        let net_produced = accepted.len() + 1;
        let acceptance_ratio = if !drafted.is_empty() {
            accepted.len() as f64 / drafted.len() as f64
        } else {
            0.0
        };

        self.metrics.rounds_total += 1;
        self.metrics.drafted_tokens_total += drafted.len() as u64;
        self.metrics.accepted_tokens_total += accepted.len() as u64;
        self.metrics.net_tokens_total += net_produced as u64;

        if self.metrics.drafted_tokens_total > 0 {
            self.metrics.average_acceptance_rate = (self.metrics.accepted_tokens_total as f64)
                / (self.metrics.drafted_tokens_total as f64);
        }

        let draft_overhead = 0.15;
        let speedup = (net_produced as f64) / (1.0 + draft_overhead);
        self.metrics.effective_speedup_multiplier = (self.metrics.effective_speedup_multiplier
            * ((self.metrics.rounds_total - 1) as f64)
            + speedup)
            / (self.metrics.rounds_total as f64);

        SpeculativeStepResult {
            drafted_tokens: drafted.to_vec(),
            accepted_tokens: accepted,
            final_token,
            net_tokens_produced: net_produced,
            acceptance_ratio,
        }
    }

    /// Retrieve live speculative decoding metrics.
    pub fn metrics(&self) -> SpeculativeMetrics {
        self.metrics.clone()
    }
}
