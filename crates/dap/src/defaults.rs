//! Turning a `LaunchConfig` (from launch.json or a per-language default) into
//! the body of the adapter's `launch`/`attach` request.

use crate::adapters::{AdapterKind, Flavor};
use crate::error::{DapError, Result};
use crate::launch_json::LaunchConfig;
use crate::subst::{substitute, SubstContext};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

/// A sensible config for the active file when the workspace has no launch.json.
/// Rust and C-family need a built binary, so `program` is filled by the caller
/// (see [`rust_binary`]); Go debugs the file's package directly.
pub fn default_config(file: &Path, workspace: &Path) -> Option<LaunchConfig> {
    let ext = file.extension()?.to_str()?;
    let kind = AdapterKind::from_extension(ext)?;
    let (type_name, program) = match kind {
        AdapterKind::Lldb => ("lldb", None),
        AdapterKind::Debugpy => ("python", Some(file.to_string_lossy().into_owned())),
        AdapterKind::JsDebug => ("pwa-node", Some(file.to_string_lossy().into_owned())),
        AdapterKind::Delve => ("go", file.parent().map(|d| d.to_string_lossy().into_owned())),
    };
    let name = format!("Debug {}", file.file_name()?.to_string_lossy());
    let cwd = workspace.to_string_lossy().into_owned();
    let raw = json!({"name": name, "type": type_name, "request": "launch", "program": program, "cwd": cwd});
    Some(LaunchConfig {
        name,
        kind: type_name.into(),
        request: "launch".into(),
        program,
        args: vec![],
        cwd: Some(cwd),
        env: Map::new(),
        pre_launch_task: None,
        raw,
    })
}

/// Build the adapter request body. Variables are substituted first.
pub fn request_body(cfg: &LaunchConfig, flavor: Flavor, ctx: &SubstContext) -> Value {
    let mut body = substitute(&cfg.raw, ctx);
    let obj = body.as_object_mut().expect("config is an object");
    obj.entry("cwd").or_insert_with(|| json!(ctx.workspace_folder.to_string_lossy()));
    match AdapterKind::from_type(&cfg.kind) {
        Some(AdapterKind::Lldb) => lldb_fixups(obj, flavor),
        Some(AdapterKind::Debugpy) => {
            obj.entry("console").or_insert(json!("internalConsole"));
            obj.entry("justMyCode").or_insert(json!(false));
            if !obj.contains_key("module") {
                obj.entry("program").or_insert(Value::Null);
            }
        }
        Some(AdapterKind::JsDebug) => {
            obj.insert("type".into(), json!("pwa-node"));
            obj.entry("console").or_insert(json!("internalConsole"));
        }
        Some(AdapterKind::Delve) => {
            obj.entry("mode").or_insert(json!("debug"));
        }
        None => {}
    }
    body
}

fn lldb_fixups(obj: &mut Map<String, Value>, flavor: Flavor) {
    obj.entry("stopOnEntry").or_insert(json!(false));
    if flavor == Flavor::LldbDap {
        // lldb-dap wants `KEY=VALUE` strings; CodeLLDB wants an object.
        if let Some(Value::Object(env)) = obj.get("env").cloned() {
            let list: Vec<Value> = env
                .iter()
                .map(|(k, v)| json!(format!("{k}={}", v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string()))))
                .collect();
            obj.insert("env".into(), Value::Array(list));
        }
        obj.remove("type");
        obj.remove("name");
        obj.remove("request");
    }
}

/// Run `cargo build` in `workspace` and return the path of the (last) built
/// binary. Runs the workspace's build scripts, so callers must have the
/// user's go-ahead (trusted workspace, explicit Run click).
pub fn rust_binary(workspace: &Path) -> Result<PathBuf> {
    let mut cmd = std::process::Command::new("cargo");
    cmd.args(["build", "--message-format=json"]).current_dir(workspace).stderr(std::process::Stdio::null());
    core_kit::runtime_env::apply_to(&mut cmd);
    let out = cmd.output()?;
    if !out.status.success() {
        return Err(DapError::Adapter("cargo build failed".into()));
    }
    last_executable(&String::from_utf8_lossy(&out.stdout))
        .ok_or_else(|| DapError::Adapter("cargo build produced no binary target".into()))
}

/// Last `compiler-artifact` message carrying an `executable`.
pub fn last_executable(cargo_json_lines: &str) -> Option<PathBuf> {
    cargo_json_lines
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|v| v["reason"] == "compiler-artifact")
        .filter_map(|v| v["executable"].as_str().map(PathBuf::from))
        .next_back()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx() -> SubstContext {
        SubstContext { workspace_folder: "/w".into(), file: None, env: Some(Default::default()) }
    }

    #[test]
    fn lldb_dap_gets_env_list_and_no_type() {
        let cfg = &crate::launch_json::parse(
            r#"{"configurations":[{"name":"n","type":"lldb","request":"launch","program":"${workspaceFolder}/a","env":{"A":"1"}}]}"#,
        )
        .unwrap()[0];
        let b = request_body(cfg, Flavor::LldbDap, &ctx());
        assert_eq!(b["program"], "/w/a");
        assert_eq!(b["env"][0], "A=1");
        assert!(b.get("type").is_none());
        let c = request_body(cfg, Flavor::CodeLldb, &ctx());
        assert_eq!(c["env"]["A"], "1");
    }

    #[test]
    fn defaults_per_language() {
        let ws = Path::new("/w");
        let py = default_config(Path::new("/w/x.py"), ws).unwrap();
        assert_eq!((py.kind.as_str(), py.program.as_deref()), ("python", Some("/w/x.py")));
        assert_eq!(default_config(Path::new("/w/cmd/main.go"), ws).unwrap().program.as_deref(), Some("/w/cmd"));
        assert!(default_config(Path::new("/w/readme.md"), ws).is_none());
    }

    #[test]
    fn picks_last_cargo_executable() {
        let s = "{\"reason\":\"compiler-artifact\",\"executable\":null}\n{\"reason\":\"compiler-artifact\",\"executable\":\"/t/app\"}\n{\"reason\":\"build-finished\"}";
        assert_eq!(last_executable(s), Some(PathBuf::from("/t/app")));
    }
}
