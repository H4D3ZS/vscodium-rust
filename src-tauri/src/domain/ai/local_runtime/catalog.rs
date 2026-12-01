//! The curated model table and the policy that matches it to hardware.

use super::download::ModelSource;
use super::hardware::HardwareProfile;
use super::recipe::RuntimePlan;
use serde::{Deserialize, Serialize};

const BUNDLED: &str = include_str!("models.toml");
/// Runtime + activations on top of weights and KV cache.
const OVERHEAD_MB: u64 = 600;
/// Context the "does it fit" test is run at: enough for real agent turns.
const FIT_CTX: u64 = 8192;
/// A model must fit with this much slack (percent over its requirement).
const HEADROOM_PCT: u64 = 120;
const CTX_STEPS: [u64; 4] = [32768, 16384, 8192, 4096];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModelKind {
    Chat,
    Embedding,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelEntry {
    pub id: String,
    pub name: String,
    pub kind: ModelKind,
    /// Lemonade recipe family: `llamacpp` or `ryzenai-llm`.
    pub recipe: String,
    /// Name in Lemonade's model registry; empty when Lemonade has no entry.
    #[serde(default)]
    pub lemonade: String,
    pub size_mb: u64,
    pub layers: u64,
    pub kv_heads: u64,
    pub head_dim: u64,
    pub ctx_max: u64,
    pub quality: u32,
    pub coder: bool,
    pub auto_pick: bool,
    pub license: String,
    #[serde(default)]
    pub gguf_repo: String,
    #[serde(default)]
    pub gguf_file: String,
    #[serde(default)]
    pub gguf_sha256: String,
    #[serde(default)]
    pub gguf_size: u64,
}

#[derive(Deserialize)]
struct File {
    model: Vec<ModelEntry>,
}

#[derive(Debug, Clone, Default)]
pub struct Catalog {
    pub models: Vec<ModelEntry>,
}

/// A catalog model as a plain download (llama.cpp fallback backend).
#[derive(Debug, Clone)]
pub struct GgufSource {
    repo: String,
    file: String,
    sha256: String,
    size: u64,
}

impl ModelSource for GgufSource {
    fn url(&self) -> String {
        format!("https://huggingface.co/{}/resolve/main/{}", self.repo, self.file)
    }
    fn file_name(&self) -> String {
        self.file.clone()
    }
    fn sha256(&self) -> Option<String> {
        Some(self.sha256.clone())
    }
    fn size(&self) -> Option<u64> {
        Some(self.size)
    }
}

impl ModelEntry {
    /// f16 K+V cache for `ctx` tokens, in MB.
    pub fn kv_mb(&self, ctx: u64) -> u64 {
        (2 * self.layers * self.kv_heads * self.head_dim * 2 * ctx) / (1024 * 1024)
    }

    pub fn required_mb(&self, ctx: u64) -> u64 {
        self.size_mb + self.kv_mb(ctx) + OVERHEAD_MB
    }

    /// Direct-download description, when the catalog carries a GGUF for it.
    pub fn gguf(&self) -> Option<GgufSource> {
        (!self.gguf_file.is_empty() && !self.gguf_repo.is_empty()).then(|| GgufSource {
            repo: self.gguf_repo.clone(),
            file: self.gguf_file.clone(),
            sha256: self.gguf_sha256.clone(),
            size: self.gguf_size,
        })
    }
}

/// Which catalog entries a backend can serve at all.
pub type Usable<'a> = &'a dyn Fn(&ModelEntry) -> bool;

impl Catalog {
    pub fn parse(toml_text: &str) -> Result<Self, String> {
        toml::from_str::<File>(toml_text).map(|f| Catalog { models: f.model }).map_err(|e| e.to_string())
    }

    pub fn bundled() -> Self {
        Self::parse(BUNDLED).expect("bundled models.toml is valid")
    }

    /// Community override from `<data dir>/vscodium-rust/models-catalog.toml`,
    /// falling back to the bundled table when absent or malformed.
    pub fn load() -> Self {
        let user = super::paths::data_root().join("models-catalog.toml");
        std::fs::read_to_string(user).ok().and_then(|t| Self::parse(&t).ok()).unwrap_or_else(Self::bundled)
    }

    pub fn get(&self, id: &str) -> Option<&ModelEntry> {
        self.models.iter().find(|m| m.id == id)
    }

    /// Chat models the plan's recipes can run and the backend can serve.
    fn chat(&self, plan: &RuntimePlan, usable: Usable) -> Vec<&ModelEntry> {
        let ok = |m: &&ModelEntry| m.kind == ModelKind::Chat && plan.allows(&m.recipe) && usable(m);
        self.models.iter().filter(ok).collect()
    }

    pub fn embedding(&self, plan: &RuntimePlan, usable: Usable) -> Option<&ModelEntry> {
        self.models
            .iter()
            .filter(|m| m.kind == ModelKind::Embedding && m.auto_pick && plan.allows(&m.recipe) && usable(m))
            .max_by_key(|m| m.quality)
    }

    pub fn fits(&self, m: &ModelEntry, hw: &HardwareProfile) -> bool {
        m.required_mb(FIT_CTX) * HEADROOM_PCT / 100 <= hw.model_budget_mb()
    }

    /// The best auto-pickable chat model that fits with headroom. Ties go to
    /// coder models, then to the plan's earlier recipe (the NPU before the GPU).
    pub fn recommend(&self, hw: &HardwareProfile, plan: &RuntimePlan, usable: Usable) -> Option<&ModelEntry> {
        let rank = |m: &ModelEntry| plan.recipes.iter().position(|r| r.family() == m.recipe).unwrap_or(usize::MAX);
        self.chat(plan, usable)
            .into_iter()
            .filter(|m| m.auto_pick && self.fits(m, hw))
            .max_by_key(|m| (m.quality, m.coder, std::cmp::Reverse(rank(m))))
    }

    /// Every servable chat model, best first, for the Advanced list; the bool
    /// says whether it fits this machine.
    pub fn choices(&self, hw: &HardwareProfile, plan: &RuntimePlan, usable: Usable) -> Vec<(&ModelEntry, bool)> {
        let mut v: Vec<_> = self.chat(plan, usable).into_iter().map(|m| (m, self.fits(m, hw))).collect();
        v.sort_by_key(|(m, _)| std::cmp::Reverse(m.quality));
        v
    }

    /// Largest context window (tokens) that fits next to `m` in memory.
    pub fn context_for(&self, m: &ModelEntry, hw: &HardwareProfile) -> u64 {
        let budget = hw.model_budget_mb();
        CTX_STEPS
            .iter()
            .copied()
            .filter(|c| *c <= m.ctx_max)
            .find(|c| m.required_mb(*c) <= budget)
            .unwrap_or(4096)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::ai::local_runtime::hardware::{GpuInfo, GpuVendor, NpuInfo};
    use crate::domain::ai::local_runtime::recipe::plan_for;

    fn lemonade(m: &ModelEntry) -> bool {
        !m.lemonade.is_empty()
    }

    fn gguf(m: &ModelEntry) -> bool {
        m.gguf().is_some()
    }

    fn mac(ram_gb: u64) -> HardwareProfile {
        HardwareProfile {
            os: "macos".into(),
            arch: "aarch64".into(),
            cpu_cores: 8,
            total_ram_mb: ram_gb * 1024,
            free_ram_mb: ram_gb * 512,
            gpus: vec![GpuInfo { vendor: GpuVendor::Apple, name: "Apple M".into(), vram_mb: ram_gb * 1024, unified: true }],
            npu: None,
        }
    }

    fn ryzen_ai(ram_gb: u64) -> HardwareProfile {
        HardwareProfile {
            os: "windows".into(),
            arch: "x86_64".into(),
            cpu_cores: 12,
            total_ram_mb: ram_gb * 1024,
            free_ram_mb: ram_gb * 512,
            gpus: vec![GpuInfo { vendor: GpuVendor::Amd, name: "Radeon 890M".into(), vram_mb: 0, unified: true }],
            npu: Some(NpuInfo { name: "NPU".into(), family: "XDNA2".into() }),
        }
    }

    fn pick(hw: &HardwareProfile, usable: Usable) -> String {
        let c = Catalog::bundled();
        let plan = plan_for(hw, false);
        c.recommend(hw, &plan, usable).map(|m| m.id.clone()).unwrap_or_default()
    }

    #[test]
    fn bundled_table_parses_and_every_entry_is_servable_somewhere() {
        let c = Catalog::bundled();
        assert!(c.models.len() >= 10);
        assert!(c.models.iter().all(|m| !m.lemonade.is_empty() || m.gguf().is_some()), "unservable entry");
        assert!(c.models.iter().filter_map(|m| m.gguf()).all(|g| g.sha256.len() == 64));
    }

    #[test]
    fn lemonade_recommendation_scales_with_memory() {
        assert_eq!(pick(&mac(4), &lemonade), "qwen3-0.6b");
        assert_eq!(pick(&mac(8), &lemonade), "qwen3-4b-instruct-2507");
        assert_eq!(pick(&mac(16), &lemonade), "qwen3-8b");
        assert_eq!(pick(&mac(32), &lemonade), "qwen3-14b");
        assert_eq!(pick(&mac(64), &lemonade), "qwen3-coder-30b-a3b");
        assert_eq!(pick(&mac(1), &lemonade), "");
    }

    #[test]
    fn llamacpp_fallback_prefers_coder_ggufs() {
        assert_eq!(pick(&mac(8), &gguf), "qwen2.5-coder-1.5b");
        assert_eq!(pick(&mac(16), &gguf), "qwen2.5-coder-7b");
        assert_eq!(pick(&mac(32), &gguf), "qwen2.5-coder-14b");
        assert_eq!(pick(&mac(64), &gguf), "qwen3-coder-30b-a3b");
    }

    #[test]
    fn ryzen_ai_gets_npu_models_only_on_its_plan() {
        let c = Catalog::bundled();
        let hw = ryzen_ai(32);
        let plan = plan_for(&hw, false);
        let ids: Vec<_> = c.choices(&hw, &plan, &lemonade).iter().map(|(m, _)| m.id.clone()).collect();
        assert!(ids.contains(&"qwen2.5-coder-7b-npu".to_string()));
        let mut linux = ryzen_ai(32);
        linux.os = "linux".into();
        let lp = plan_for(&linux, false);
        assert!(c.choices(&linux, &lp, &lemonade).iter().all(|(m, _)| m.recipe == "llamacpp"));
    }

    #[test]
    fn npu_wins_a_tie_on_a_ryzen_ai_box() {
        // 24 GB (budget 12 GB): the NPU coder 7B (58) outscores every GGUF that fits.
        assert_eq!(pick(&ryzen_ai(24), &lemonade), "qwen2.5-coder-7b-npu");
        // With equal scores the plan's earlier recipe (the NPU) takes the tie.
        let mut c = Catalog::bundled();
        for (id, q) in [("qwen3-8b-npu", 55), ("qwen3-14b", 1), ("qwen2.5-coder-7b-npu", 1), ("qwen3-coder-30b-a3b", 1)] {
            c.models.iter_mut().find(|m| m.id == id).unwrap().quality = q;
        }
        let hw = ryzen_ai(32);
        let plan = plan_for(&hw, false);
        assert_eq!(c.recommend(&hw, &plan, &lemonade).unwrap().id, "qwen3-8b-npu");
    }

    #[test]
    fn embedding_follows_the_backend() {
        let c = Catalog::bundled();
        let plan = plan_for(&mac(16), false);
        assert_eq!(c.embedding(&plan, &lemonade).unwrap().lemonade, "Qwen3-Embedding-0.6B-GGUF");
        assert_eq!(c.embedding(&plan, &gguf).unwrap().id, "nomic-embed-text-v1.5");
    }

    #[test]
    fn context_shrinks_when_kv_cache_does_not_fit() {
        let c = Catalog::bundled();
        let big = c.get("qwen2.5-coder-14b").unwrap();
        assert_eq!(c.context_for(big, &mac(64)), 32768);
        assert!(c.context_for(big, &mac(16)) < 32768);
    }

    #[test]
    fn bad_user_catalog_is_rejected() {
        assert!(Catalog::parse("not = [toml").is_err());
        assert_eq!(Catalog::parse("model = []").unwrap().models.len(), 0);
    }
}
