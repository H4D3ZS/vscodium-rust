//! Choosing the pinned official llama.cpp build for this machine.
//!
//! Nothing is taken from the network at selection time: tag, URL and sha256
//! come from `pins.rs`. The suffix encodes OS, arch and backend
//! (`macos-arm64.tar.gz`, `ubuntu-vulkan-x64.tar.gz`, `win-cpu-x64.zip`, ...).

use super::super::download::ModelSource;
use super::super::hardware::{GpuVendor, HardwareProfile};
use super::pins;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Flavor {
    Metal,
    Vulkan,
    Cpu,
}

#[derive(Debug, Clone)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
    /// `sha256:<hex>`.
    pub digest: Option<String>,
}

impl ModelSource for Asset {
    fn url(&self) -> String {
        self.url.clone()
    }
    fn file_name(&self) -> String {
        self.name.clone()
    }
    fn sha256(&self) -> Option<String> {
        self.digest.as_ref().and_then(|d| d.strip_prefix("sha256:")).map(str::to_string)
    }
    fn size(&self) -> Option<u64> {
        Some(self.size)
    }
}

/// Backends to try, best first, for this machine. Vulkan is the portable GPU
/// path (AMD, Intel and NVIDIA without a CUDA toolkit); CPU is the last resort.
pub fn flavors(hw: &HardwareProfile) -> Vec<Flavor> {
    if hw.os == "macos" {
        return vec![Flavor::Metal];
    }
    let mut v = Vec::new();
    if !hw.gpus.is_empty() || hw.has_vendor(GpuVendor::Nvidia) {
        v.push(Flavor::Vulkan);
    }
    v.push(Flavor::Cpu);
    v
}

/// The pinned asset suffix for a platform and backend, if one is published.
pub fn suffix(os: &str, arch: &str, flavor: &Flavor) -> Option<String> {
    let a = match arch {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        _ => return None,
    };
    Some(match (os, flavor) {
        ("macos", Flavor::Metal | Flavor::Cpu) => format!("macos-{a}.tar.gz"),
        ("linux", Flavor::Vulkan) => format!("ubuntu-vulkan-{a}.tar.gz"),
        ("linux", Flavor::Cpu) => format!("ubuntu-{a}.tar.gz"),
        ("windows", Flavor::Vulkan) => format!("win-vulkan-{a}.zip"),
        ("windows", Flavor::Cpu) => format!("win-cpu-{a}.zip"),
        _ => return None,
    })
}

/// The pinned build for this machine. No network; the digest is mandatory.
pub fn pinned_for(hw: &HardwareProfile) -> Result<(String, Flavor, Vec<Asset>), String> {
    flavors(hw)
        .into_iter()
        .find_map(|fl| {
            let asset = suffix(&hw.os, &hw.arch, &fl).and_then(|s| pins::pinned_asset(&s))?;
            Some((pins::TAG.to_string(), fl, vec![asset]))
        })
        .ok_or_else(|| format!("no pinned llama.cpp build for {}-{}", hw.os, hw.arch))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::ai::local_runtime::hardware::GpuInfo;

    fn hw(os: &str, arch: &str, vendors: &[GpuVendor]) -> HardwareProfile {
        HardwareProfile {
            os: os.into(),
            arch: arch.into(),
            cpu_cores: 8,
            total_ram_mb: 16384,
            free_ram_mb: 8000,
            gpus: vendors
                .iter()
                .map(|v| GpuInfo { vendor: *v, name: "g".into(), vram_mb: 8192, unified: false })
                .collect(),
            npu: None,
        }
    }

    fn pick(os: &str, arch: &str, v: &[GpuVendor]) -> (Flavor, String) {
        let (tag, f, a) = pinned_for(&hw(os, arch, v)).unwrap();
        assert_eq!(tag, pins::TAG);
        (f, a[0].name.clone())
    }

    #[test]
    fn mac_arm64_gets_metal_build() {
        assert_eq!(pick("macos", "aarch64", &[GpuVendor::Apple]), (Flavor::Metal, "llama-b12893-bin-macos-arm64.tar.gz".into()));
    }

    #[test]
    fn gpus_get_vulkan_and_cpu_only_gets_cpu() {
        assert_eq!(pick("linux", "x86_64", &[GpuVendor::Amd]).1, "llama-b12893-bin-ubuntu-vulkan-x64.tar.gz");
        assert_eq!(pick("windows", "x86_64", &[GpuVendor::Nvidia]).1, "llama-b12893-bin-win-vulkan-x64.zip");
        assert_eq!(pick("windows", "aarch64", &[GpuVendor::Intel]).1, "llama-b12893-bin-win-vulkan-arm64.zip");
        assert_eq!(pick("linux", "aarch64", &[]).1, "llama-b12893-bin-ubuntu-arm64.tar.gz");
    }

    #[test]
    fn every_selectable_asset_is_pinned_with_a_digest() {
        for (os, arch) in [("macos", "aarch64"), ("macos", "x86_64"), ("linux", "x86_64"), ("linux", "aarch64"), ("windows", "x86_64"), ("windows", "aarch64")] {
            for gpus in [&[][..], &[GpuVendor::Amd][..]] {
                let (_, _, assets) = pinned_for(&hw(os, arch, gpus)).unwrap_or_else(|e| panic!("{os}-{arch}: {e}"));
                assert!(assets.iter().all(|a| a.sha256().is_some_and(|h| h.len() == 64)), "{os}-{arch}");
            }
        }
    }

    #[test]
    fn unknown_platform_selects_nothing() {
        assert!(pinned_for(&hw("freebsd", "x86_64", &[])).is_err());
    }
}
