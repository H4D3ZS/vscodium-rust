//! The curated model table and the policy that matches it to hardware.

use super::download::ModelSource;
use super::hardware::HardwareProfile;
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
    pub repo: String,
    pub file: String,
    pub size_bytes: u64,
    pub sha256: String,
    pub layers: u64,
    pub kv_heads: u64,
    pub head_dim: u64,
    pub ctx_max: u64,
    pub quality: u32,
    pub coder: bool,
    pub auto_pick: bool,
    pub license: String,
}

#[derive(Deserialize)]
struct File {
    model: Vec<ModelEntry>,
}

#[derive(Debug, Clone, Default)]
pub struct Catalog {
    pub models: Vec<ModelEntry>,
}

impl ModelEntry {
    pub fn size_mb(&self) -> u64 {
        self.size_bytes.div_ceil(1024 * 1024)
    }

    /// f16 K+V cache for `ctx` tokens, in MB.
    pub fn kv_mb(&self, ctx: u64) -> u64 {
        (2 * self.layers * self.kv_heads * self.head_dim * 2 * ctx) / (1024 * 1024)
    }

    pub fn required_mb(&self, ctx: u64) -> u64 {
        self.size_mb() + self.kv_mb(ctx) + OVERHEAD_MB
    }
}

impl ModelSource for ModelEntry {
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
        Some(self.size_bytes)
    }
}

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

    pub fn chat(&self) -> impl Iterator<Item = &ModelEntry> {
        self.models.iter().filter(|m| m.kind == ModelKind::Chat)
    }

    pub fn embedding(&self) -> Option<&ModelEntry> {
        self.models.iter().find(|m| m.kind == ModelKind::Embedding)
    }

    pub fn fits(&self, m: &ModelEntry, hw: &HardwareProfile) -> bool {
        m.required_mb(FIT_CTX) * HEADROOM_PCT / 100 <= hw.model_budget_mb()
    }

    /// The best auto-pickable chat model that fits with headroom.
    pub fn recommend(&self, hw: &HardwareProfile) -> Option<&ModelEntry> {
        self.chat().filter(|m| m.auto_pick && self.fits(m, hw)).max_by_key(|m| (m.quality, m.coder))
    }

    /// Every chat model, best first, for the Advanced list; the bool says
    /// whether it fits this machine.
    pub fn choices(&self, hw: &HardwareProfile) -> Vec<(&ModelEntry, bool)> {
        let mut v: Vec<_> = self.chat().map(|m| (m, self.fits(m, hw))).collect();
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
    use crate::domain::ai::local_runtime::hardware::{GpuInfo, GpuVendor};

    fn mac(ram_gb: u64) -> HardwareProfile {
        HardwareProfile {
            os: "macos".into(),
            arch: "aarch64".into(),
            cpu_cores: 8,
            total_ram_mb: ram_gb * 1024,
            free_ram_mb: ram_gb * 512,
            gpus: vec![GpuInfo { vendor: GpuVendor::Apple, name: "Apple M".into(), vram_mb: ram_gb * 1024, unified: true }],
        }
    }

    fn pick(ram_gb: u64) -> String {
        Catalog::bundled().recommend(&mac(ram_gb)).map(|m| m.id.clone()).unwrap_or_default()
    }

    #[test]
    fn bundled_table_parses_with_one_embedding_model() {
        let c = Catalog::bundled();
        assert!(c.chat().count() >= 5);
        assert_eq!(c.embedding().unwrap().id, "nomic-embed-text-v1.5");
        assert!(c.models.iter().all(|m| m.sha256.len() == 64 && m.file.ends_with(".gguf")));
    }

    #[test]
    fn recommendation_scales_with_memory() {
        assert_eq!(pick(3), "qwen2.5-coder-0.5b");
        assert_eq!(pick(4), "qwen2.5-coder-1.5b");
        assert_eq!(pick(8), "qwen2.5-coder-1.5b", "3B is non-commercial, never auto-picked");
        assert_eq!(pick(16), "qwen2.5-coder-7b");
        assert_eq!(pick(32), "qwen2.5-coder-14b");
        assert_eq!(pick(64), "qwen3-coder-30b-a3b");
    }

    #[test]
    fn nothing_fits_a_tiny_machine() {
        assert_eq!(pick(1), "");
    }

    #[test]
    fn context_shrinks_when_kv_cache_does_not_fit() {
        let c = Catalog::bundled();
        let big = c.get("qwen2.5-coder-14b").unwrap();
        assert_eq!(c.context_for(big, &mac(64)), 32768);
        assert!(c.context_for(big, &mac(16)) < 32768);
        let small = c.get("qwen2.5-coder-1.5b").unwrap();
        assert_eq!(c.context_for(small, &mac(8)), 32768);
    }

    #[test]
    fn choices_flag_what_does_not_fit() {
        let c = Catalog::bundled();
        let hw = mac(8);
        let ch = c.choices(&hw);
        assert!(ch.iter().any(|(m, fit)| m.id == "qwen2.5-coder-7b" && !fit));
        assert!(ch.iter().any(|(m, fit)| m.id == "qwen2.5-coder-3b" && *fit));
    }

    #[test]
    fn user_catalog_text_overrides() {
        assert!(Catalog::parse("not = [toml").is_err());
        assert_eq!(Catalog::parse("model = []").unwrap().models.len(), 0);
    }
}
