//! Choosing the right official llama.cpp build for this machine.
//!
//! The asset names are the contract: `llama-<tag>-bin-<suffix>.(tar.gz|zip)`,
//! where the suffix encodes OS, arch and backend (`macos-arm64`,
//! `ubuntu-vulkan-x64`, `win-cuda-12.4-x64`, ...). Selection is pure so it is
//! tested against real asset names.

use super::super::download::ModelSource;
use super::super::hardware::{GpuVendor, HardwareProfile};
use serde::Deserialize;

const RELEASES_API: &str = "https://api.github.com/repos/ggml-org/llama.cpp/releases?per_page=8";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Flavor {
    Metal,
    Cuda,
    Vulkan,
    Cpu,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Asset {
    pub name: String,
    #[serde(rename = "browser_download_url")]
    pub url: String,
    pub size: u64,
    /// `sha256:<hex>` as published by GitHub.
    #[serde(default)]
    pub digest: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Release {
    pub tag_name: String,
    pub assets: Vec<Asset>,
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
    if hw.has_vendor(GpuVendor::Nvidia) {
        v.push(Flavor::Cuda);
    }
    if !hw.gpus.is_empty() {
        v.push(Flavor::Vulkan);
    }
    v.push(Flavor::Cpu);
    v
}

/// The `-bin-<suffix>` part for a platform and backend, if one is published.
pub fn suffix(os: &str, arch: &str, flavor: &Flavor) -> Option<String> {
    let a = match arch {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        _ => return None,
    };
    Some(match (os, flavor) {
        ("macos", Flavor::Metal | Flavor::Cpu) => format!("macos-{a}"),
        ("linux", Flavor::Cuda) if a == "x64" => "ubuntu-cuda-12.8-x64".into(),
        ("linux", Flavor::Vulkan) => format!("ubuntu-vulkan-{a}"),
        ("linux", Flavor::Cpu) => format!("ubuntu-{a}"),
        ("windows", Flavor::Cuda) if a == "x64" => "win-cuda-12.4-x64".into(),
        ("windows", Flavor::Vulkan) => format!("win-vulkan-{a}"),
        ("windows", Flavor::Cpu) => format!("win-cpu-{a}"),
        _ => return None,
    })
}

fn find<'a>(r: &'a Release, prefix: &str, suffix: &str) -> Option<&'a Asset> {
    let needle = format!("-bin-{suffix}.");
    r.assets.iter().find(|a| a.name.starts_with(prefix) && a.name.contains(&needle))
}

/// The archives to fetch from `release`: the server build and, for CUDA, the
/// matching `cudart` runtime libraries (no CUDA toolkit needed on the user's
/// machine).
pub fn select_assets(release: &Release, hw: &HardwareProfile) -> Option<(Flavor, Vec<Asset>)> {
    for fl in flavors(hw) {
        let Some(sfx) = suffix(&hw.os, &hw.arch, &fl) else { continue };
        let Some(main) = find(release, "llama-", &sfx) else { continue };
        let mut assets = vec![main.clone()];
        if fl == Flavor::Cuda {
            match find(release, "cudart-", &sfx) {
                Some(rt) => assets.push(rt.clone()),
                None => continue,
            }
        }
        return Some((fl, assets));
    }
    None
}

/// Newest recent release that has a build for this machine.
pub async fn latest_for(hw: &HardwareProfile) -> Result<(String, Flavor, Vec<Asset>), String> {
    let releases: Vec<Release> = reqwest::Client::new()
        .get(RELEASES_API)
        .header("User-Agent", "vscodium-rust-local-ai")
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| format!("cannot reach GitHub releases: {e}"))?
        .json()
        .await
        .map_err(|e| format!("unexpected GitHub response: {e}"))?;
    releases
        .iter()
        .find_map(|r| select_assets(r, hw).map(|(f, a)| (r.tag_name.clone(), f, a)))
        .ok_or_else(|| format!("no llama.cpp build for {}-{}", hw.os, hw.arch))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::ai::local_runtime::hardware::GpuInfo;

    fn release() -> Release {
        let names = [
            "cudart-llama-bin-win-cuda-12.4-x64.zip",
            "cudart-llama-b12893-bin-ubuntu-cuda-12.8-x64.tar.gz",
            "llama-b12893-bin-macos-arm64.tar.gz",
            "llama-b12893-bin-macos-x64.tar.gz",
            "llama-b12893-bin-ubuntu-x64.tar.gz",
            "llama-b12893-bin-ubuntu-vulkan-x64.tar.gz",
            "llama-b12893-bin-ubuntu-cuda-12.8-x64.tar.gz",
            "llama-b12893-bin-win-cpu-x64.zip",
            "llama-b12893-bin-win-vulkan-x64.zip",
            "llama-b12893-bin-win-cuda-12.4-x64.zip",
        ];
        Release {
            tag_name: "b12893".into(),
            assets: names
                .iter()
                .map(|n| Asset { name: n.to_string(), url: format!("https://x/{n}"), size: 1, digest: Some("sha256:ab".into()) })
                .collect(),
        }
    }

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

    fn pick(os: &str, arch: &str, v: &[GpuVendor]) -> (Flavor, Vec<String>) {
        let (f, a) = select_assets(&release(), &hw(os, arch, v)).unwrap();
        (f, a.into_iter().map(|a| a.name).collect())
    }

    #[test]
    fn mac_arm64_gets_metal_build() {
        let (f, a) = pick("macos", "aarch64", &[GpuVendor::Apple]);
        assert_eq!((f, a), (Flavor::Metal, vec!["llama-b12893-bin-macos-arm64.tar.gz".to_string()]));
    }

    #[test]
    fn nvidia_gets_cuda_plus_cudart() {
        let (f, a) = pick("windows", "x86_64", &[GpuVendor::Nvidia]);
        assert_eq!(f, Flavor::Cuda);
        assert_eq!(a, ["llama-b12893-bin-win-cuda-12.4-x64.zip", "cudart-llama-bin-win-cuda-12.4-x64.zip"]);
        let (_, a) = pick("linux", "x86_64", &[GpuVendor::Nvidia]);
        assert!(a[1].starts_with("cudart-"));
    }

    #[test]
    fn amd_and_intel_get_vulkan_and_cpu_only_gets_cpu() {
        assert_eq!(pick("linux", "x86_64", &[GpuVendor::Amd]).1, ["llama-b12893-bin-ubuntu-vulkan-x64.tar.gz"]);
        assert_eq!(pick("windows", "x86_64", &[GpuVendor::Intel]).1, ["llama-b12893-bin-win-vulkan-x64.zip"]);
        assert_eq!(pick("linux", "x86_64", &[]).1, ["llama-b12893-bin-ubuntu-x64.tar.gz"]);
    }

    #[test]
    fn falls_back_when_cuda_runtime_asset_missing() {
        let mut r = release();
        r.assets.retain(|a| !a.name.starts_with("cudart-"));
        let (f, _) = select_assets(&r, &hw("linux", "x86_64", &[GpuVendor::Nvidia])).unwrap();
        assert_eq!(f, Flavor::Vulkan);
    }

    #[test]
    fn unknown_platform_selects_nothing_and_digest_parses() {
        assert!(select_assets(&release(), &hw("freebsd", "x86_64", &[])).is_none());
        assert_eq!(release().assets[0].sha256().as_deref(), Some("ab"));
    }
}
