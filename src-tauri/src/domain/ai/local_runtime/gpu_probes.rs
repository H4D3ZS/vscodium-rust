//! Concrete GPU probes. Each is a thin command wrapper around a pure parser;
//! the parsers are what the tests exercise against captured tool output.

use super::hardware::{run_tool, GpuInfo, GpuProbe, GpuVendor};
use serde_json::Value;

/// Probes in priority order for this platform. `total_ram_mb` feeds the Apple
/// probe (unified memory is system RAM).
pub fn default_probes(total_ram_mb: u64) -> Vec<Box<dyn GpuProbe>> {
    let mut v: Vec<Box<dyn GpuProbe>> = Vec::new();
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        v.push(Box::new(AppleProbe { total_ram_mb }));
    }
    v.push(Box::new(NvidiaSmiProbe));
    if cfg!(target_os = "linux") {
        v.push(Box::new(RocmSmiProbe));
        v.push(Box::new(AmdSmiProbe));
        v.push(Box::new(LspciProbe));
    }
    if cfg!(target_os = "windows") {
        v.push(Box::new(WindowsProbe));
    }
    v
}

// ---- Apple ---------------------------------------------------------------

pub struct AppleProbe {
    pub total_ram_mb: u64,
}

impl GpuProbe for AppleProbe {
    fn name(&self) -> &'static str {
        "apple"
    }
    fn probe(&self) -> Vec<GpuInfo> {
        let brand = run_tool("/usr/sbin/sysctl", &["-n", "machdep.cpu.brand_string"]).unwrap_or_default();
        vec![apple_gpu(&brand, self.total_ram_mb)]
    }
}

/// Apple Silicon: the GPU is the chip, memory is unified, API is Metal.
pub fn apple_gpu(brand_string: &str, total_ram_mb: u64) -> GpuInfo {
    let name = brand_string.trim();
    let name = if name.is_empty() { "Apple Silicon" } else { name };
    GpuInfo { vendor: GpuVendor::Apple, name: name.to_string(), vram_mb: total_ram_mb, unified: true }
}

// ---- NVIDIA --------------------------------------------------------------

pub struct NvidiaSmiProbe;

impl GpuProbe for NvidiaSmiProbe {
    fn name(&self) -> &'static str {
        "nvidia-smi"
    }
    fn probe(&self) -> Vec<GpuInfo> {
        run_tool("nvidia-smi", &["--query-gpu=name,memory.total", "--format=csv,noheader,nounits"])
            .map(|o| parse_nvidia_smi(&o))
            .unwrap_or_default()
    }
}

/// `name, memory.total` CSV rows, MiB, no units.
pub fn parse_nvidia_smi(out: &str) -> Vec<GpuInfo> {
    out.lines()
        .filter_map(|l| {
            let (name, mem) = l.rsplit_once(',')?;
            Some(GpuInfo {
                vendor: GpuVendor::Nvidia,
                name: name.trim().to_string(),
                vram_mb: mem.trim().parse().ok()?,
                unified: false,
            })
        })
        .collect()
}

// ---- AMD (Linux) ---------------------------------------------------------

/// A ROCm tool (`rocm-smi` / `amd-smi`) answers with at least one GPU.
pub fn rocm_visible() -> bool {
    cfg!(target_os = "linux") && (!RocmSmiProbe.probe().is_empty() || !AmdSmiProbe.probe().is_empty())
}

pub struct RocmSmiProbe;

impl GpuProbe for RocmSmiProbe {
    fn name(&self) -> &'static str {
        "rocm-smi"
    }
    fn probe(&self) -> Vec<GpuInfo> {
        run_tool("rocm-smi", &["--showproductname", "--showmeminfo", "vram", "--json"])
            .map(|o| parse_rocm_smi(&o))
            .unwrap_or_default()
    }
}

/// `rocm-smi --json`: `{"card0": {"Card Series": "...", "VRAM Total Memory (B)": "..."}}`.
/// Key spelling drifts between ROCm releases, so match on substrings.
pub fn parse_rocm_smi(json: &str) -> Vec<GpuInfo> {
    let Ok(Value::Object(cards)) = serde_json::from_str::<Value>(json) else { return vec![] };
    cards
        .iter()
        .filter(|(k, _)| k.starts_with("card"))
        .filter_map(|(_, v)| {
            let obj = v.as_object()?;
            let find = |needle: &str| {
                obj.iter().find(|(k, _)| k.to_lowercase().contains(needle)).map(|(_, v)| v)
            };
            let bytes = find("vram total memory")?;
            let bytes: u64 = bytes.as_str().map(str::to_string).unwrap_or_else(|| bytes.to_string()).trim().parse().ok()?;
            let name = find("card series").or_else(|| find("card model")).and_then(|n| n.as_str()).unwrap_or("AMD GPU");
            Some(GpuInfo { vendor: GpuVendor::Amd, name: name.to_string(), vram_mb: bytes / (1024 * 1024), unified: false })
        })
        .collect()
}

pub struct AmdSmiProbe;

impl GpuProbe for AmdSmiProbe {
    fn name(&self) -> &'static str {
        "amd-smi"
    }
    fn probe(&self) -> Vec<GpuInfo> {
        run_tool("amd-smi", &["static", "--asic", "--vram", "--json"])
            .map(|o| parse_amd_smi(&o))
            .unwrap_or_default()
    }
}

/// `amd-smi static --json`: a list (or `{"gpu_data": [...]}`) of
/// `{"asic": {"market_name"}, "vram": {"size": {"value", "unit"}}}`.
pub fn parse_amd_smi(json: &str) -> Vec<GpuInfo> {
    let Ok(root) = serde_json::from_str::<Value>(json) else { return vec![] };
    let list = root.get("gpu_data").cloned().unwrap_or(root);
    let Some(arr) = list.as_array() else { return vec![] };
    arr.iter()
        .filter_map(|g| {
            let name = g.pointer("/asic/market_name")?.as_str()?.to_string();
            let size = g.pointer("/vram/size")?;
            let value = size.get("value").and_then(|v| v.as_f64().or_else(|| v.as_str()?.parse().ok()))?;
            let mb = match size.get("unit").and_then(|u| u.as_str()).unwrap_or("MB") {
                "GB" => value * 1024.0,
                "B" => value / (1024.0 * 1024.0),
                _ => value,
            };
            Some(GpuInfo { vendor: GpuVendor::Amd, name, vram_mb: mb as u64, unified: false })
        })
        .collect()
}

// ---- lspci (Linux: AMD/Intel/other without a vendor tool) ----------------

pub struct LspciProbe;

impl GpuProbe for LspciProbe {
    fn name(&self) -> &'static str {
        "lspci"
    }
    fn probe(&self) -> Vec<GpuInfo> {
        run_tool("lspci", &["-mm"]).map(|o| parse_lspci(&o)).unwrap_or_default()
    }
}

/// Split `a "b c" "d"` into fields, honouring quotes.
fn quoted_fields(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_q = false;
    for c in line.chars() {
        match c {
            '"' if in_q => {
                out.push(std::mem::take(&mut cur));
                in_q = false;
            }
            '"' => in_q = true,
            c if in_q => cur.push(c),
            _ => {}
        }
    }
    out
}

/// Display controllers from `lspci -mm`. VRAM is unknown here; Intel iGPUs are
/// marked unified, Arc cards are not.
pub fn parse_lspci(out: &str) -> Vec<GpuInfo> {
    out.lines()
        .filter_map(|l| {
            let f = quoted_fields(l);
            let class = f.first()?.to_lowercase();
            if !(class.contains("vga") || class.contains("3d controller") || class.contains("display controller")) {
                return None;
            }
            let name = format!("{} {}", f.get(1)?, f.get(2)?);
            let vendor = GpuVendor::from_name(&name);
            let unified = vendor == GpuVendor::Intel && !name.contains("Arc");
            Some(GpuInfo { vendor, name, vram_mb: 0, unified })
        })
        .collect()
}

// ---- Windows (registry qwMemorySize; DXGI-equivalent, no 4 GB cap) -------

pub struct WindowsProbe;

const WIN_PS: &str = r"Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}\0*' -ErrorAction SilentlyContinue | ForEach-Object { [pscustomobject]@{Name=$_.DriverDesc; Bytes=$_.'HardwareInformation.qwMemorySize'} } | ConvertTo-Json";
const WIN_WMI_PS: &str = "Get-CimInstance Win32_VideoController | ForEach-Object { [pscustomobject]@{Name=$_.Name; Bytes=$_.AdapterRAM} } | ConvertTo-Json";

impl GpuProbe for WindowsProbe {
    fn name(&self) -> &'static str {
        "windows"
    }
    fn probe(&self) -> Vec<GpuInfo> {
        let run = |script: &str| run_tool("powershell", &["-NoProfile", "-NonInteractive", "-Command", script]);
        let reg = run(WIN_PS).map(|o| parse_windows_gpus(&o)).unwrap_or_default();
        if !reg.is_empty() {
            return reg;
        }
        run(WIN_WMI_PS).map(|o| parse_windows_gpus(&o)).unwrap_or_default()
    }
}

/// PowerShell `ConvertTo-Json` of `{Name, Bytes}`: one object or an array, and
/// `Bytes` may be null (iGPUs) or a number.
pub fn parse_windows_gpus(json: &str) -> Vec<GpuInfo> {
    let Ok(v) = serde_json::from_str::<Value>(json.trim_start_matches('\u{feff}')) else { return vec![] };
    let items = match v {
        Value::Array(a) => a,
        o @ Value::Object(_) => vec![o],
        _ => return vec![],
    };
    items
        .iter()
        .filter_map(|i| {
            let name = i.get("Name")?.as_str()?.trim().to_string();
            if name.to_lowercase().contains("basic render") || name.to_lowercase().contains("remote display") {
                return None;
            }
            let bytes = i.get("Bytes").and_then(Value::as_u64).unwrap_or(0);
            let vendor = GpuVendor::from_name(&name);
            Some(GpuInfo {
                vendor,
                name,
                vram_mb: bytes / (1024 * 1024),
                unified: vendor == GpuVendor::Intel && bytes == 0,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nvidia_smi_csv() {
        let out = "NVIDIA GeForce RTX 4070 Laptop GPU, 8188\nNVIDIA GeForce RTX 3060, 12288\n";
        let g = parse_nvidia_smi(out);
        assert_eq!(g.len(), 2);
        assert_eq!((g[0].name.as_str(), g[0].vram_mb), ("NVIDIA GeForce RTX 4070 Laptop GPU", 8188));
        assert_eq!(g[1].vram_mb, 12288);
        assert!(parse_nvidia_smi("NVIDIA-SMI has failed because it couldn't communicate").is_empty());
    }

    #[test]
    fn rocm_smi_json() {
        let out = r#"{"card0": {"Card Series": "Radeon RX 7900 XTX", "Card Model": "0x744c",
            "VRAM Total Memory (B)": "25753026560", "VRAM Total Used Memory (B)": "320000000"},
            "system": {"Driver version": "6.7.0"}}"#;
        let g = parse_rocm_smi(out);
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].vendor, GpuVendor::Amd);
        assert_eq!(g[0].vram_mb, 24560);
        assert_eq!(g[0].name, "Radeon RX 7900 XTX");
    }

    #[test]
    fn amd_smi_json_both_shapes() {
        let item = r#"{"gpu": 0, "asic": {"market_name": "AMD Radeon RX 7800 XT"},
            "vram": {"type": "GDDR6", "size": {"value": 16384, "unit": "MB"}}}"#;
        assert_eq!(parse_amd_smi(&format!("[{item}]"))[0].vram_mb, 16384);
        let wrapped = format!(r#"{{"gpu_data": [{item}]}}"#);
        assert_eq!(parse_amd_smi(&wrapped)[0].name, "AMD Radeon RX 7800 XT");
        let gb = r#"[{"asic": {"market_name": "X"}, "vram": {"size": {"value": 8, "unit": "GB"}}}]"#;
        assert_eq!(parse_amd_smi(gb)[0].vram_mb, 8192);
        assert!(parse_amd_smi("not json").is_empty());
    }

    #[test]
    fn lspci_picks_display_controllers() {
        let out = "00:02.0 \"VGA compatible controller\" \"Intel Corporation\" \"Alder Lake-P GT2 [Iris Xe Graphics]\" -r0c -p00 \"Lenovo\" \"Device 22d0\"\n\
                   00:1f.3 \"Audio device\" \"Intel Corporation\" \"Alder Lake PCH-P High Definition Audio\" -r01\n\
                   03:00.0 \"VGA compatible controller\" \"Intel Corporation\" \"DG2 [Arc A770]\" -rc8\n";
        let g = parse_lspci(out);
        assert_eq!(g.len(), 2);
        assert!(g[0].unified && g[0].vendor == GpuVendor::Intel);
        assert!(!g[1].unified, "Arc is a discrete card");
    }

    #[test]
    fn windows_json_single_and_array() {
        let one = r#"{"Name": "NVIDIA GeForce RTX 4080", "Bytes": 17163091968}"#;
        let g = parse_windows_gpus(one);
        assert_eq!((g[0].vendor, g[0].vram_mb), (GpuVendor::Nvidia, 16368));
        let many = r#"[{"Name":"Intel(R) UHD Graphics 770","Bytes":null},
            {"Name":"AMD Radeon RX 6800","Bytes":17163091968},
            {"Name":"Microsoft Basic Render Driver","Bytes":0}]"#;
        let g = parse_windows_gpus(many);
        assert_eq!(g.len(), 2);
        assert!(g[0].unified && g[0].vram_mb == 0);
        assert_eq!(g[1].vendor, GpuVendor::Amd);
    }

    #[test]
    fn apple_brand_string() {
        let g = apple_gpu("Apple M2 Pro\n", 32768);
        assert_eq!((g.name.as_str(), g.vram_mb, g.unified), ("Apple M2 Pro", 32768, true));
        assert_eq!(apple_gpu("", 8192).name, "Apple Silicon");
    }
}
