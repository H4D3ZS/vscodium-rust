//! Which Lemonade recipe/backend fits this hardware.
//!
//! Names follow Lemonade's own: the `ryzenai-llm` recipe runs AMD OGA models
//! on the Ryzen AI NPU (hybrid with the iGPU), and the `llamacpp` recipe takes
//! a backend: `rocm`, `vulkan`, `cuda`, `metal`, `cpu`. AMD comes first.

use super::hardware::{GpuVendor, HardwareProfile};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Recipe {
    /// `ryzenai-llm`: Ryzen AI NPU (+ iGPU hybrid), Windows, XDNA2.
    RyzenAiHybrid,
    LlamaRocm,
    LlamaVulkan,
    LlamaCuda,
    LlamaMetal,
    LlamaCpu,
}

impl Recipe {
    /// Lemonade's recipe id (`ryzenai-llm`, `llamacpp`); catalog entries name it.
    pub fn family(self) -> &'static str {
        match self {
            Self::RyzenAiHybrid => "ryzenai-llm",
            _ => "llamacpp",
        }
    }

    /// The `llamacpp_backend` value, for llama.cpp recipes.
    pub fn llamacpp_backend(self) -> Option<&'static str> {
        match self {
            Self::LlamaRocm => Some("rocm"),
            Self::LlamaVulkan => Some("vulkan"),
            Self::LlamaCuda => Some("cuda"),
            Self::LlamaMetal => Some("metal"),
            Self::LlamaCpu => Some("cpu"),
            Self::RyzenAiHybrid => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::RyzenAiHybrid => "Ryzen AI hybrid (NPU + iGPU)",
            Self::LlamaRocm => "llama.cpp ROCm (AMD GPU)",
            Self::LlamaVulkan => "llama.cpp Vulkan",
            Self::LlamaCuda => "llama.cpp CUDA (NVIDIA)",
            Self::LlamaMetal => "llama.cpp Metal (Apple GPU)",
            Self::LlamaCpu => "llama.cpp CPU",
        }
    }
}

/// The recipes this machine can use, best first, and why.
#[derive(Debug, Clone, PartialEq)]
pub struct RuntimePlan {
    pub recipes: Vec<Recipe>,
    pub reason: String,
}

impl RuntimePlan {
    pub fn primary(&self) -> Recipe {
        self.recipes[0]
    }

    pub fn allows(&self, family: &str) -> bool {
        self.recipes.iter().any(|r| r.family() == family)
    }
}

/// ROCm needs a supported Radeon plus the ROCm stack; we only claim it on
/// Linux where `rocm-smi`/`amd-smi` answered (the probe found a GPU through
/// them). Windows and everything else uses Vulkan, which Lemonade ships for
/// every Radeon.
fn amd_gpu_recipe(hw: &HardwareProfile, rocm_visible: bool) -> Recipe {
    if hw.os == "linux" && rocm_visible {
        Recipe::LlamaRocm
    } else {
        Recipe::LlamaVulkan
    }
}

/// Pick recipes for `hw`. `rocm_visible` says a ROCm tool reported the GPU.
pub fn plan_for(hw: &HardwareProfile, rocm_visible: bool) -> RuntimePlan {
    let mut recipes = Vec::new();
    let reason;
    let amd_gpu = hw.has_vendor(GpuVendor::Amd);
    if hw.os == "windows" && hw.npu.as_ref().is_some_and(|n| n.family == "XDNA2") {
        recipes.push(Recipe::RyzenAiHybrid);
        recipes.push(amd_gpu_recipe(hw, rocm_visible));
        reason = "Ryzen AI NPU (XDNA2) detected: hybrid NPU + iGPU models run fastest and leave the GPU free".to_string();
    } else if amd_gpu {
        let r = amd_gpu_recipe(hw, rocm_visible);
        recipes.push(r);
        reason = format!("AMD Radeon GPU detected: {}", r.label());
    } else if hw.is_apple_silicon() {
        recipes.push(Recipe::LlamaMetal);
        reason = "Apple Silicon: Metal with unified memory".to_string();
    } else if hw.has_vendor(GpuVendor::Nvidia) {
        recipes.push(Recipe::LlamaCuda);
        recipes.push(Recipe::LlamaVulkan);
        reason = "NVIDIA GPU detected: CUDA".to_string();
    } else if !hw.gpus.is_empty() {
        recipes.push(Recipe::LlamaVulkan);
        reason = "GPU detected: Vulkan".to_string();
    } else {
        reason = "No usable GPU: CPU inference".to_string();
    }
    if !recipes.iter().any(|r| *r == Recipe::LlamaCpu) {
        recipes.push(Recipe::LlamaCpu);
    }
    RuntimePlan { recipes, reason }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::ai::local_runtime::hardware::{GpuInfo, NpuInfo};

    fn hw(os: &str, arch: &str, vendors: &[GpuVendor], npu: Option<&str>) -> HardwareProfile {
        HardwareProfile {
            os: os.into(),
            arch: arch.into(),
            cpu_cores: 8,
            total_ram_mb: 32768,
            free_ram_mb: 16000,
            gpus: vendors
                .iter()
                .map(|v| GpuInfo { vendor: *v, name: "g".into(), vram_mb: 8192, unified: false })
                .collect(),
            npu: npu.map(|f| NpuInfo { name: "NPU".into(), family: f.into() }),
        }
    }

    #[test]
    fn ryzen_ai_on_windows_prefers_hybrid_then_vulkan() {
        let p = plan_for(&hw("windows", "x86_64", &[GpuVendor::Amd], Some("XDNA2")), false);
        assert_eq!(p.recipes, [Recipe::RyzenAiHybrid, Recipe::LlamaVulkan, Recipe::LlamaCpu]);
        assert_eq!(p.primary().family(), "ryzenai-llm");
        assert!(p.allows("llamacpp"));
    }

    #[test]
    fn xdna1_and_linux_never_get_the_hybrid_recipe() {
        let old = plan_for(&hw("windows", "x86_64", &[GpuVendor::Amd], Some("XDNA")), false);
        assert_eq!(old.primary(), Recipe::LlamaVulkan);
        let lin = plan_for(&hw("linux", "x86_64", &[GpuVendor::Amd], Some("XDNA2")), true);
        assert_eq!(lin.primary(), Recipe::LlamaRocm);
        assert!(!lin.allows("ryzenai-llm"));
    }

    #[test]
    fn amd_gpu_rocm_only_when_a_rocm_tool_sees_it() {
        assert_eq!(plan_for(&hw("linux", "x86_64", &[GpuVendor::Amd], None), true).primary(), Recipe::LlamaRocm);
        assert_eq!(plan_for(&hw("linux", "x86_64", &[GpuVendor::Amd], None), false).primary(), Recipe::LlamaVulkan);
        assert_eq!(plan_for(&hw("windows", "x86_64", &[GpuVendor::Amd], None), true).primary(), Recipe::LlamaVulkan);
    }

    #[test]
    fn other_vendors_and_cpu_fallback() {
        assert_eq!(plan_for(&hw("macos", "aarch64", &[GpuVendor::Apple], None), false).primary(), Recipe::LlamaMetal);
        assert_eq!(plan_for(&hw("linux", "x86_64", &[GpuVendor::Nvidia], None), false).primary(), Recipe::LlamaCuda);
        assert_eq!(plan_for(&hw("windows", "x86_64", &[GpuVendor::Intel], None), false).primary(), Recipe::LlamaVulkan);
        let cpu = plan_for(&hw("linux", "x86_64", &[], None), false);
        assert_eq!(cpu.recipes, [Recipe::LlamaCpu]);
        assert_eq!(Recipe::LlamaCuda.llamacpp_backend(), Some("cuda"));
        assert_eq!(Recipe::RyzenAiHybrid.llamacpp_backend(), None);
    }
}
