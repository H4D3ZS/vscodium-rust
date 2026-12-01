//! AMD Ryzen AI NPU (XDNA) detection.
//!
//! The device shows up differently per OS: a PnP device named "NPU Compute
//! Accelerator Device" / "AMD IPU Device" on Windows, a PCI "Signal processing
//! controller" (amdxdna driver) on Linux. The CPU brand string ("AMD Ryzen AI 9
//! HX 370") settles the generation: Ryzen AI 300 / Max parts are XDNA2, which is
//! what Lemonade's `ryzenai-llm` recipe needs.

use super::hardware::{run_tool, NpuInfo, NpuProbe};
use serde_json::Value;

pub fn default_probes(cpu_brand: &str) -> Vec<Box<dyn NpuProbe>> {
    let mut v: Vec<Box<dyn NpuProbe>> = Vec::new();
    if cfg!(target_os = "windows") {
        v.push(Box::new(WindowsPnpProbe { cpu_brand: cpu_brand.to_string() }));
    }
    if cfg!(target_os = "linux") {
        v.push(Box::new(LspciNpuProbe { cpu_brand: cpu_brand.to_string() }));
    }
    v
}

/// XDNA generation from the CPU brand string; `None` for non-Ryzen-AI parts.
pub fn family_from_cpu(brand: &str) -> &'static str {
    if brand.to_lowercase().contains("ryzen ai") {
        "XDNA2"
    } else {
        "XDNA"
    }
}

fn is_npu_name(name: &str) -> bool {
    let n = name.to_lowercase();
    n.contains("npu") || n.contains("ipu") || n.contains("xdna") || n.contains("ryzen ai")
}

// ---- Windows ---------------------------------------------------------------

pub struct WindowsPnpProbe {
    cpu_brand: String,
}

const PNP_PS: &str = "Get-PnpDevice -PresentOnly -ErrorAction SilentlyContinue | Where-Object { $_.FriendlyName -match 'NPU|IPU|XDNA' } | Select-Object FriendlyName,Status | ConvertTo-Json";

impl NpuProbe for WindowsPnpProbe {
    fn probe(&self) -> Option<NpuInfo> {
        let out = run_tool("powershell", &["-NoProfile", "-NonInteractive", "-Command", PNP_PS])?;
        parse_pnp_npu(&out, &self.cpu_brand)
    }
}

/// `Get-PnpDevice | ConvertTo-Json`: one object or an array of
/// `{FriendlyName, Status}`; only a healthy (`OK`) device counts.
pub fn parse_pnp_npu(json: &str, cpu_brand: &str) -> Option<NpuInfo> {
    let v: Value = serde_json::from_str(json.trim_start_matches('\u{feff}')).ok()?;
    let items = match v {
        Value::Array(a) => a,
        o @ Value::Object(_) => vec![o],
        _ => return None,
    };
    items.iter().find_map(|i| {
        let name = i.get("FriendlyName")?.as_str()?;
        let ok = i.get("Status").and_then(Value::as_str).map_or(true, |s| s == "OK");
        (ok && is_npu_name(name)).then(|| NpuInfo { name: name.to_string(), family: family_from_cpu(cpu_brand).into() })
    })
}

// ---- Linux -----------------------------------------------------------------

pub struct LspciNpuProbe {
    cpu_brand: String,
}

impl NpuProbe for LspciNpuProbe {
    fn probe(&self) -> Option<NpuInfo> {
        // amdxdna exposes /dev/accel/accel*; lspci tells us what it is.
        let out = run_tool("lspci", &["-mm"])?;
        parse_lspci_npu(&out, &self.cpu_brand)
    }
}

/// An AMD PCI function that is an accelerator, not a display controller.
pub fn parse_lspci_npu(out: &str, cpu_brand: &str) -> Option<NpuInfo> {
    out.lines().find_map(|l| {
        let low = l.to_lowercase();
        let accel = low.contains("signal processing") || low.contains("processing accelerator");
        let amd = low.contains("advanced micro devices") || low.contains("\"amd");
        (accel && amd && is_npu_name(&low)).then(|| {
            let name = l.split('"').nth(5).unwrap_or("AMD NPU").to_string();
            NpuInfo { name, family: family_from_cpu(cpu_brand).into() }
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const STRIX: &str = "AMD Ryzen AI 9 HX 370 w/ Radeon 890M";

    #[test]
    fn windows_pnp_json_single_object_and_array() {
        let one = r#"{"FriendlyName":"NPU Compute Accelerator Device","Status":"OK"}"#;
        let n = parse_pnp_npu(one, STRIX).unwrap();
        assert_eq!((n.name.as_str(), n.family.as_str()), ("NPU Compute Accelerator Device", "XDNA2"));
        let many = r#"[{"FriendlyName":"AMD IPU Device","Status":"Error"},
                       {"FriendlyName":"AMD IPU Device","Status":"OK"}]"#;
        assert!(parse_pnp_npu(many, "AMD Ryzen 7 7840U w/ Radeon 780M").is_some_and(|n| n.family == "XDNA"));
        assert!(parse_pnp_npu(r#"[{"FriendlyName":"AMD IPU Device","Status":"Error"}]"#, STRIX).is_none());
        assert!(parse_pnp_npu("", STRIX).is_none());
    }

    #[test]
    fn lspci_finds_the_xdna_function_only() {
        let out = "00:08.1 \"PCI bridge\" \"Advanced Micro Devices, Inc. [AMD]\" \"Strix Internal GPP Bridge\" -r00\n\
                   65:00.1 \"Signal processing controller\" \"Advanced Micro Devices, Inc. [AMD]\" \"Strix/Krackan/Strix Halo Neural Processing Unit [NPU]\" -r10\n";
        let n = parse_lspci_npu(out, STRIX).unwrap();
        assert!(n.name.contains("Neural Processing Unit"), "{}", n.name);
        assert_eq!(n.family, "XDNA2");
        assert!(parse_lspci_npu("00:02.0 \"VGA compatible controller\" \"Intel\" \"UHD\"", STRIX).is_none());
    }

    #[test]
    fn generation_from_brand() {
        assert_eq!(family_from_cpu("AMD Ryzen AI MAX+ 395 w/ Radeon 8060S"), "XDNA2");
        assert_eq!(family_from_cpu("AMD Ryzen 9 7940HS w/ Radeon 780M"), "XDNA");
    }
}
