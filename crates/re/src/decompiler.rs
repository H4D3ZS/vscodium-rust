//! The decompiler backend abstraction. Backends are external, user-supplied
//! tools (Ghidra headless, IDA Pro's idalib); none is bundled. Selection order:
//! IDA (feature `ida` and an install found), then Ghidra, else a clear error.

use crate::model::Function;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub struct XRef {
    pub from: u64,
    pub to: u64,
    pub kind: String,
}

/// One backend. Targets are only ever read and analyzed, never executed.
/// Operations a backend cannot do return `Err` explaining why.
pub trait Decompiler: Send + Sync {
    fn name(&self) -> &'static str;
    fn functions(&self, target: &Path, filter: &str, max: usize) -> Result<Vec<Function>, String>;
    /// `function` is a name or an address (`0x401000`).
    fn decompile(&self, target: &Path, function: &str) -> Result<String, String>;
    fn disassemble(&self, target: &Path, function: &str) -> Result<String, String>;
    fn xrefs(&self, target: &Path, addr: u64) -> Result<Vec<XRef>, String>;
    fn rename(&self, target: &Path, addr: u64, name: &str) -> Result<(), String>;
    fn comment(&self, target: &Path, addr: u64, text: &str) -> Result<(), String>;
}

/// Where external tools were found; the caller (engine) fills it from its
/// tool-path resolver, `locate_*` add the env-var fallbacks.
#[derive(Debug, Clone, Default)]
pub struct Locations {
    pub ghidra_headless: Option<PathBuf>,
    pub ida_binary: Option<PathBuf>,
}

/// `analyzeHeadless` from the hint, else `$GHIDRA_INSTALL_DIR/support/`.
pub fn locate_ghidra(hint: Option<PathBuf>) -> Option<PathBuf> {
    if let Some(h) = hint.filter(|p| p.is_file()) {
        return Some(h);
    }
    let dir = PathBuf::from(std::env::var_os("GHIDRA_INSTALL_DIR")?);
    let name = if cfg!(windows) {
        "analyzeHeadless.bat"
    } else {
        "analyzeHeadless"
    };
    Some(dir.join("support").join(name)).filter(|p| p.is_file())
}

/// IDA's install directory: `$IDADIR`, else the parent of a resolved `ida` binary.
pub fn locate_ida(hint: Option<PathBuf>) -> Option<PathBuf> {
    let env = std::env::var_os("IDADIR").map(PathBuf::from);
    env.or_else(|| hint.and_then(|h| h.parent().map(Path::to_path_buf)))
        .filter(|p| p.is_dir())
}

pub fn ida_compiled_in() -> bool {
    cfg!(feature = "ida")
}

/// Every usable backend, in preference order.
pub fn available(loc: &Locations) -> Vec<Box<dyn Decompiler>> {
    let mut out: Vec<Box<dyn Decompiler>> = Vec::new();
    #[cfg(feature = "ida")]
    if let Some(dir) = locate_ida(loc.ida_binary.clone()) {
        out.push(Box::new(crate::ida::IdaLib::new(dir)));
    }
    if let Some(p) = locate_ghidra(loc.ghidra_headless.clone()) {
        out.push(Box::new(crate::ghidra::GhidraHeadless::new(p)));
    }
    out
}

pub const NONE_INSTALLED: &str = "no decompiler installed: install Ghidra (set GHIDRA_INSTALL_DIR or put analyzeHeadless on PATH) or IDA Pro 9 (build with `--features ida` and set IDADIR); neither is bundled";

/// First backend wins; none is a clear, actionable error.
pub fn pick(backends: Vec<Box<dyn Decompiler>>) -> Result<Box<dyn Decompiler>, String> {
    backends
        .into_iter()
        .next()
        .ok_or_else(|| NONE_INSTALLED.to_string())
}

pub fn select(loc: &Locations) -> Result<Box<dyn Decompiler>, String> {
    pick(available(loc))
}

/// One line for the panel/status: which backend would be used, or why none.
pub fn describe(loc: &Locations) -> String {
    match select(loc) {
        Ok(b) => format!("decompiler: {}", b.name()),
        Err(e) => e,
    }
}

/// Parse `0x401000`, `401000h` or decimal.
pub fn parse_addr(s: &str) -> Option<u64> {
    let t = s.trim();
    if let Some(h) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        return u64::from_str_radix(h, 16).ok();
    }
    if let Some(h) = t.strip_suffix('h') {
        return u64::from_str_radix(h, 16).ok();
    }
    t.parse().ok()
}

/// Reject arguments that could be read as options or contain control chars.
pub fn check_arg(s: &str) -> Result<(), String> {
    if s.is_empty() || s.len() > 256 || s.starts_with('-') || s.chars().any(char::is_control) {
        return Err("invalid function or address argument".into());
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod fake {
    use super::*;

    /// Deterministic in-memory backend for tests of selection and tool plumbing.
    pub struct Fake(pub &'static str);

    impl Decompiler for Fake {
        fn name(&self) -> &'static str {
            self.0
        }
        fn functions(&self, _t: &Path, filter: &str, _m: usize) -> Result<Vec<Function>, String> {
            let all = [("main", 0x1000u64), ("helper", 0x2000)];
            Ok(all
                .iter()
                .filter(|(n, _)| n.contains(filter))
                .map(|(n, a)| Function {
                    name: (*n).into(),
                    address: *a,
                    size: 16,
                })
                .collect())
        }
        fn decompile(&self, _t: &Path, f: &str) -> Result<String, String> {
            Ok(format!("// {}\nint {f}(void) {{ return 0; }}", self.0))
        }
        fn disassemble(&self, _t: &Path, f: &str) -> Result<String, String> {
            Ok(format!("{f}: ret"))
        }
        fn xrefs(&self, _t: &Path, addr: u64) -> Result<Vec<XRef>, String> {
            Ok(vec![XRef {
                from: addr + 4,
                to: addr,
                kind: "call".into(),
            }])
        }
        fn rename(&self, _t: &Path, _a: u64, _n: &str) -> Result<(), String> {
            Ok(())
        }
        fn comment(&self, _t: &Path, _a: u64, _x: &str) -> Result<(), String> {
            Err("fake: comments unsupported".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fake::Fake;
    use super::*;

    #[test]
    fn first_backend_wins_and_none_is_clear() {
        let b = pick(vec![Box::new(Fake("ida")), Box::new(Fake("ghidra"))]).unwrap();
        assert_eq!(b.name(), "ida");
        let err = pick(Vec::new()).err().unwrap();
        assert!(
            err.contains("no decompiler installed")
                && err.contains("IDA")
                && err.contains("Ghidra")
        );
    }

    #[test]
    fn trait_object_round_trip() {
        let b: Box<dyn Decompiler> = Box::new(Fake("x"));
        let p = Path::new("/nonexistent");
        assert_eq!(b.functions(p, "hel", 10).unwrap()[0].name, "helper");
        assert!(b.decompile(p, "main").unwrap().contains("main"));
        assert_eq!(b.xrefs(p, 0x10).unwrap()[0].from, 0x14);
        assert!(b.rename(p, 1, "n").is_ok());
        assert!(b.comment(p, 1, "c").is_err());
    }

    #[test]
    fn parses_addresses_and_rejects_option_like_args() {
        assert_eq!(parse_addr("0x401000"), Some(0x401000));
        assert_eq!(parse_addr("401000h"), Some(0x401000));
        assert_eq!(parse_addr("main"), None);
        assert!(check_arg("--evil").is_err() && check_arg("main").is_ok());
    }

    #[test]
    fn ida_off_by_default() {
        assert_eq!(ida_compiled_in(), cfg!(feature = "ida"));
        let none = Locations::default();
        let ghidra_env = std::env::var_os("GHIDRA_INSTALL_DIR").is_some();
        if !ghidra_env && !ida_compiled_in() {
            assert!(select(&none).is_err());
        }
    }
}
