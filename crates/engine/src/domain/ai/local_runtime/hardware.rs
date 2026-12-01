//! Hardware profile: RAM plus every GPU we can find, and how much of it a
//! model may use. Probing is behind [`GpuProbe`] so the policy is testable
//! without the machine the tests happen to run on.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GpuVendor {
    Apple,
    Nvidia,
    Amd,
    Intel,
    Other,
}

impl GpuVendor {
    /// Best-effort vendor from a marketing name ("AMD Radeon RX 7900", ...).
    pub fn from_name(name: &str) -> Self {
        let n = name.to_lowercase();
        if n.contains("nvidia") || n.contains("geforce") || n.contains("quadro") || n.contains("rtx") {
            Self::Nvidia
        } else if n.contains("amd") || n.contains("radeon") || n.contains("advanced micro") {
            Self::Amd
        } else if n.contains("intel") || n.contains("arc ") || n.contains("iris") {
            Self::Intel
        } else if n.contains("apple") {
            Self::Apple
        } else {
            Self::Other
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GpuInfo {
    pub vendor: GpuVendor,
    pub name: String,
    /// Dedicated VRAM in MB; 0 when unknown or when the GPU shares system RAM.
    pub vram_mb: u64,
    /// Shares system memory (Apple Silicon, most Intel iGPUs).
    pub unified: bool,
}

/// An AMD Ryzen AI NPU (XDNA).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NpuInfo {
    pub name: String,
    /// `XDNA` (Ryzen 7040/8040) or `XDNA2` (Ryzen AI 300 / Max). Lemonade's
    /// `ryzenai-llm` recipe needs XDNA2.
    pub family: String,
}

/// An NPU discovery method; like [`GpuProbe`] it never fails loudly.
pub trait NpuProbe: Send + Sync {
    fn probe(&self) -> Option<NpuInfo>;
}

/// What the machine can run, as the catalog and runtime manager see it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HardwareProfile {
    pub os: String,
    pub arch: String,
    pub cpu_cores: usize,
    pub total_ram_mb: u64,
    pub free_ram_mb: u64,
    pub gpus: Vec<GpuInfo>,
    #[serde(default)]
    pub npu: Option<NpuInfo>,
}

impl HardwareProfile {
    pub fn has_vendor(&self, v: GpuVendor) -> bool {
        self.gpus.iter().any(|g| g.vendor == v)
    }

    pub fn is_apple_silicon(&self) -> bool {
        self.os == "macos" && self.arch == "aarch64"
    }

    /// Largest dedicated VRAM across GPUs, 0 if none reports any.
    pub fn best_vram_mb(&self) -> u64 {
        self.gpus.iter().filter(|g| !g.unified).map(|g| g.vram_mb).max().unwrap_or(0)
    }

    /// Memory (MB) a model plus its KV cache may occupy.
    ///
    /// Apple: Metal may wire roughly two thirds of unified memory (three
    /// quarters from 36 GB up). A discrete GPU with room runs fully offloaded
    /// out of VRAM; otherwise (or on CPU) half of system RAM, which leaves the
    /// OS, the editor and the user's other tools alive.
    pub fn model_budget_mb(&self) -> u64 {
        if self.is_apple_silicon() {
            let pct = if self.total_ram_mb >= 36 * 1024 { 75 } else { 66 };
            return self.total_ram_mb * pct / 100;
        }
        let ram = self.total_ram_mb / 2;
        let vram = self.best_vram_mb() * 92 / 100;
        ram.max(vram)
    }

    /// Whether `-ngl 99` is worth passing (a GPU backend can hold the model).
    pub fn gpu_offload(&self, needed_mb: u64) -> bool {
        self.is_apple_silicon() || (self.best_vram_mb() * 92 / 100) >= needed_mb
    }
}

/// One way of discovering GPUs. Probes never fail loudly: a missing tool just
/// yields nothing.
pub trait GpuProbe: Send + Sync {
    fn name(&self) -> &'static str;
    fn probe(&self) -> Vec<GpuInfo>;
}

/// Run a command and return stdout when it exits 0.
pub fn run_tool(program: &str, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new(program).args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Combine probes in priority order. A later GPU is dropped when an earlier
/// probe already reported that vendor's card (same name, or the later one has
/// no VRAM figure), so `nvidia-smi` wins over the generic PCI listing.
pub fn collect_gpus(probes: &[Box<dyn GpuProbe>]) -> Vec<GpuInfo> {
    let mut gpus: Vec<GpuInfo> = Vec::new();
    for p in probes {
        for g in p.probe() {
            let dup = gpus
                .iter()
                .any(|e| e.vendor == g.vendor && (e.name == g.name || (g.vram_mb == 0 && e.vram_mb > 0)));
            if !dup {
                gpus.push(g);
            }
        }
    }
    gpus
}

pub fn profile_from(
    total_ram_mb: u64,
    free_ram_mb: u64,
    cpu_cores: usize,
    gpus: Vec<GpuInfo>,
    npu: Option<NpuInfo>,
) -> HardwareProfile {
    HardwareProfile {
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        cpu_cores,
        total_ram_mb,
        free_ram_mb,
        gpus,
        npu,
    }
}

fn sys_cpu_brand() -> String {
    let mut sys = sysinfo::System::new();
    sys.refresh_cpu();
    sys.cpus().first().map(|c| c.brand().to_string()).unwrap_or_default()
}

/// Probe this machine with the platform's default probes.
pub fn detect() -> HardwareProfile {
    let mut sys = sysinfo::System::new();
    sys.refresh_memory();
    let mb = |b: u64| b / (1024 * 1024);
    let total = mb(sys.total_memory());
    let gpus = collect_gpus(&super::gpu_probes::default_probes(total));
    let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
    let cpu = sys_cpu_brand();
    let npu = super::npu_probes::default_probes(&cpu).iter().find_map(|p| p.probe());
    profile_from(total, mb(sys.available_memory()), cores, gpus, npu)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gpu(v: GpuVendor, name: &str, vram: u64) -> GpuInfo {
        GpuInfo { vendor: v, name: name.into(), vram_mb: vram, unified: false }
    }

    fn pc(ram: u64, gpus: Vec<GpuInfo>) -> HardwareProfile {
        HardwareProfile {
            os: "linux".into(),
            arch: "x86_64".into(),
            cpu_cores: 8,
            total_ram_mb: ram,
            free_ram_mb: ram / 2,
            gpus,
            npu: None,
        }
    }

    #[test]
    fn apple_budget_is_two_thirds_then_three_quarters() {
        let mut p = pc(16 * 1024, vec![]);
        p.os = "macos".into();
        p.arch = "aarch64".into();
        assert_eq!(p.model_budget_mb(), 16 * 1024 * 66 / 100);
        p.total_ram_mb = 64 * 1024;
        assert_eq!(p.model_budget_mb(), 48 * 1024);
    }

    #[test]
    fn discrete_gpu_budget_beats_half_ram() {
        let p = pc(16 * 1024, vec![gpu(GpuVendor::Nvidia, "RTX 4090", 24 * 1024)]);
        assert_eq!(p.model_budget_mb(), 24 * 1024 * 92 / 100);
        assert!(p.gpu_offload(8000));
        let cpu = pc(16 * 1024, vec![]);
        assert_eq!(cpu.model_budget_mb(), 8 * 1024);
        assert!(!cpu.gpu_offload(1000));
    }

    #[test]
    fn dedupes_the_same_card_across_probes() {
        struct P(Vec<GpuInfo>);
        impl GpuProbe for P {
            fn name(&self) -> &'static str {
                "t"
            }
            fn probe(&self) -> Vec<GpuInfo> {
                self.0.clone()
            }
        }
        let a = gpu(GpuVendor::Nvidia, "RTX 3060", 12288);
        let b = gpu(GpuVendor::Nvidia, "NVIDIA GeForce RTX 3060", 0);
        let probes: Vec<Box<dyn GpuProbe>> = vec![Box::new(P(vec![a])), Box::new(P(vec![b]))];
        assert_eq!(collect_gpus(&probes).len(), 1);
    }

    #[test]
    fn vendor_from_name() {
        assert_eq!(GpuVendor::from_name("AMD Radeon RX 7900 XTX"), GpuVendor::Amd);
        assert_eq!(GpuVendor::from_name("Intel(R) Arc(TM) A770"), GpuVendor::Intel);
        assert_eq!(GpuVendor::from_name("NVIDIA GeForce RTX 4070"), GpuVendor::Nvidia);
    }
}
