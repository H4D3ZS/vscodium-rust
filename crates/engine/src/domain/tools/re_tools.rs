//! In-process static reverse-engineering tools (`re_*`), backed by the `re`
//! crate. No MCP server and no subprocess except the user's own Ghidra.
//!
//! Every call is authorized per target by the scope guard
//! ([`crate::domain::security::scope::file_target`]) before any byte is read,
//! and analysis never executes the target.

use super::registry::AiTools;
use super::tool_paths;
use crate::domain::security::scope::file_target;
use anyhow::Result;
use re::decompiler::{self, check_arg, parse_addr, Decompiler};
use serde_json::{json, Value};
use std::path::Path;

/// Where the user's Ghidra / IDA live, from the shared tool-path resolver.
pub fn locations() -> re::Locations {
    re::Locations {
        ghidra_headless: tool_paths::find_named("analyzeHeadless"),
        ida_binary: tool_paths::find_named("ida"),
    }
}

impl AiTools {
    pub(crate) async fn handle_re_tool(&self, name: &str, args: Value) -> Result<Value> {
        let Some(raw) = args.get("path").and_then(Value::as_str) else {
            return Ok(json!({ "status": "error", "error": "missing 'path'" }));
        };
        let workspace = self.get_root_path();
        let guard: &crate::domain::security::scope::Guard = &self.mcp_registry.guard;
        let path = match file_target::authorize(guard, &workspace, name, raw) {
            Ok(p) => p,
            Err(message) => return Ok(json!({ "status": "denied", "message": message })),
        };
        let tool = name.to_string();
        let out = tokio::task::spawn_blocking(move || {
            run_re(&tool, &path, &args, &|| decompiler::select(&locations()))
        })
        .await;
        Ok(match out {
            Ok(Ok(text)) => json!({ "status": "success", "result": text }),
            Ok(Err(e)) => json!({ "status": "error", "error": e }),
            Err(e) => json!({ "status": "error", "error": format!("analysis panicked: {e}") }),
        })
    }
}

fn arg<'a>(args: &'a Value, key: &str) -> &'a str {
    args.get(key).and_then(Value::as_str).unwrap_or("")
}

fn limit(args: &Value, default: usize) -> usize {
    args.get("limit")
        .and_then(Value::as_u64)
        .map_or(default, |n| (n as usize).clamp(1, 300))
}

type Backend<'a> = &'a dyn Fn() -> Result<Box<dyn Decompiler>, String>;

/// Run one tool on an already-authorized canonical `path`.
pub(crate) fn run_re(
    name: &str,
    path: &Path,
    args: &Value,
    backend: Backend,
) -> Result<String, String> {
    let filter = arg(args, "filter");
    match name {
        "re_inspect" => {
            let r = re::analyze_cached(path)?;
            let top = re::render::findings(&r, "")
                .lines()
                .take(5)
                .collect::<Vec<_>>()
                .join("\n");
            let status = backend().map_or_else(|e| e, |b| format!("decompiler: {}", b.name()));
            Ok(format!(
                "{}\ntop findings:\n{top}\n{status}",
                re::render::overview(&r)
            ))
        }
        "re_strings" => {
            let r = re::analyze_cached(path)?;
            Ok(re::render::strings(&r, filter, limit(args, 80)))
        }
        "re_imports" => {
            let r = re::analyze_cached(path)?;
            Ok(re::render::imports(&r, filter))
        }
        "re_findings" => {
            let r = re::analyze_cached(path)?;
            Ok(re::render::findings(&r, filter))
        }
        "re_list" => list(path, arg(args, "what"), filter, backend),
        "re_decompile" => {
            let f = arg(args, "function");
            check_arg(f)?;
            let b = backend()?;
            if args.get("asm").and_then(Value::as_bool).unwrap_or(false) {
                b.disassemble(path, f)
            } else {
                b.decompile(path, f)
            }
        }
        "re_xrefs" => {
            let a = parse_addr(arg(args, "address")).ok_or("address must be like 0x401000")?;
            let xs = backend()?.xrefs(path, a)?;
            Ok(xs
                .iter()
                .map(|x| format!("{:#x} -> {:#x} {}\n", x.from, x.to, x.kind))
                .collect::<String>())
        }
        "re_annotate" => annotate(path, args, backend),
        other => Err(format!("unknown RE tool {other}")),
    }
}

fn list(path: &Path, what: &str, filter: &str, backend: Backend) -> Result<String, String> {
    let r = re::analyze_cached(path)?;
    match what {
        "functions" if r.functions.is_empty() => {
            let fs = backend()?.functions(path, filter, 200)?;
            Ok(fs
                .iter()
                .map(|f| format!("{} @{:#x} size={}\n", f.name, f.address, f.size))
                .collect())
        }
        "functions" => Ok(re::render::functions(&r, filter, 200)),
        "entries" => Ok(re::render::entries(&r, filter, 200)),
        "sections" => Ok(r
            .sections
            .iter()
            .map(|s| {
                format!(
                    "{} off={:#x} size={} entropy={:.2} {}\n",
                    s.name, s.offset, s.size, s.entropy, s.flags
                )
            })
            .collect()),
        _ => Err("what must be functions, entries or sections".into()),
    }
}

fn annotate(path: &Path, args: &Value, backend: Backend) -> Result<String, String> {
    let a = parse_addr(arg(args, "address")).ok_or("address must be like 0x401000")?;
    let (name, comment) = (arg(args, "name"), arg(args, "comment"));
    if name.is_empty() && comment.is_empty() {
        return Err("give a name and/or a comment".into());
    }
    if name.len() > 200 || comment.len() > 2000 {
        return Err("name/comment too long".into());
    }
    let b = backend()?;
    let mut done = Vec::new();
    if !name.is_empty() {
        b.rename(path, a, name)?;
        done.push("renamed");
    }
    if !comment.is_empty() {
        b.comment(path, a, comment)?;
        done.push("commented");
    }
    Ok(format!(
        "{} {a:#x} in the {} database",
        done.join(" and "),
        b.name()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use re::decompiler::XRef;
    use re::model::Function;

    struct Fake;
    impl Decompiler for Fake {
        fn name(&self) -> &'static str {
            "fake"
        }
        fn functions(&self, _: &Path, _: &str, _: usize) -> Result<Vec<Function>, String> {
            Ok(vec![Function {
                name: "main".into(),
                address: 0x1000,
                size: 8,
            }])
        }
        fn decompile(&self, _: &Path, f: &str) -> Result<String, String> {
            Ok(format!("int {f}() {{ return 1; }}"))
        }
        fn disassemble(&self, _: &Path, f: &str) -> Result<String, String> {
            Ok(format!("{f}: ret"))
        }
        fn xrefs(&self, _: &Path, a: u64) -> Result<Vec<XRef>, String> {
            Ok(vec![XRef {
                from: a + 1,
                to: a,
                kind: "call".into(),
            }])
        }
        fn rename(&self, _: &Path, _: u64, _: &str) -> Result<(), String> {
            Ok(())
        }
        fn comment(&self, _: &Path, _: u64, _: &str) -> Result<(), String> {
            Err("no comments".into())
        }
    }

    fn fake() -> Result<Box<dyn Decompiler>, String> {
        Ok(Box::new(Fake))
    }
    fn none() -> Result<Box<dyn Decompiler>, String> {
        Err(decompiler::NONE_INSTALLED.into())
    }

    fn elf_file() -> (tempfile::TempDir, std::path::PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("t.bin");
        let mut b = b"\x7fELF\x02\x01\x01".to_vec();
        b.resize(64, 0);
        b.extend_from_slice(b"hello http://example.test/x end");
        std::fs::write(&p, b).unwrap(); // not a valid ELF: falls back to the firmware scan
        (d, p)
    }

    #[test]
    fn re_skill_pack_loads_through_the_skills_loader() {
        let names: Vec<String> = crate::hermes_skills::scan_integrated_skills()
            .into_iter()
            .filter(|s| s.source == "re")
            .map(|s| s.name)
            .collect();
        for want in [
            "re-investigate",
            "re-native",
            "re-dotnet",
            "re-electron",
            "re-android",
            "re-firmware",
        ] {
            assert!(
                names.iter().any(|n| n == want),
                "missing skill {want}: {names:?}"
            );
        }
        let body = crate::hermes_skills::load_skill_body("re-investigate").unwrap();
        assert!(body.contains("Never execute the target") && body.contains("REA"));
    }

    #[test]
    fn tools_run_over_a_file_with_and_without_a_decompiler() {
        let (_d, p) = elf_file();
        let s = run_re("re_strings", &p, &json!({ "filter": "example" }), &fake).unwrap();
        assert!(s.contains("http://example.test"));
        assert!(run_re("re_inspect", &p, &json!({}), &none)
            .unwrap()
            .contains("no decompiler installed"));
        assert!(
            run_re("re_decompile", &p, &json!({ "function": "main" }), &fake)
                .unwrap()
                .contains("int main")
        );
        assert!(run_re(
            "re_decompile",
            &p,
            &json!({ "function": "main", "asm": true }),
            &fake
        )
        .unwrap()
        .contains("ret"));
        assert!(
            run_re("re_decompile", &p, &json!({ "function": "main" }), &none)
                .unwrap_err()
                .contains("no decompiler")
        );
        assert!(run_re("re_decompile", &p, &json!({ "function": "--evil" }), &fake).is_err());
        assert!(run_re("re_xrefs", &p, &json!({ "address": "0x10" }), &fake)
            .unwrap()
            .contains("0x11 -> 0x10"));
        assert!(run_re(
            "re_annotate",
            &p,
            &json!({ "address": "0x10", "name": "x" }),
            &fake
        )
        .unwrap()
        .contains("renamed"));
        assert!(run_re(
            "re_annotate",
            &p,
            &json!({ "address": "0x10", "comment": "x" }),
            &fake
        )
        .is_err());
        assert!(run_re("re_list", &p, &json!({ "what": "bogus" }), &fake).is_err());
    }
}
