//! VS Code style `${...}` variable substitution for launch configs.

use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default)]
pub struct SubstContext {
    pub workspace_folder: PathBuf,
    /// The active editor file, if any.
    pub file: Option<PathBuf>,
    /// Overrides the process environment (tests); `None` reads the real one.
    pub env: Option<BTreeMap<String, String>>,
}

impl SubstContext {
    pub fn new(workspace: impl Into<PathBuf>, file: Option<PathBuf>) -> Self {
        Self { workspace_folder: workspace.into(), file, env: None }
    }

    fn env_var(&self, k: &str) -> String {
        match &self.env {
            Some(m) => m.get(k).cloned().unwrap_or_default(),
            None => std::env::var(k).unwrap_or_default(),
        }
    }

    fn resolve(&self, name: &str) -> Option<String> {
        let ws = &self.workspace_folder;
        let file = self.file.as_deref();
        let s = |p: &Path| p.to_string_lossy().into_owned();
        let part = |f: fn(&Path) -> Option<&std::ffi::OsStr>| -> Option<String> {
            file.and_then(f).map(|o| o.to_string_lossy().into_owned())
        };
        if let Some(var) = name.strip_prefix("env:") {
            return Some(self.env_var(var));
        }
        match name {
            "workspaceFolder" | "workspaceRoot" => Some(s(ws)),
            "workspaceFolderBasename" => ws.file_name().map(|o| o.to_string_lossy().into_owned()),
            "cwd" => Some(s(ws)),
            "userHome" => Some(self.env_var(if cfg!(windows) { "USERPROFILE" } else { "HOME" })),
            "pathSeparator" | "/" => Some(std::path::MAIN_SEPARATOR.to_string()),
            "file" => file.map(s),
            "fileBasename" => part(Path::file_name),
            "fileBasenameNoExtension" => part(Path::file_stem),
            "fileExtname" => file.and_then(|f| f.extension()).map(|e| format!(".{}", e.to_string_lossy())),
            "fileDirname" => file.and_then(Path::parent).map(s),
            "relativeFile" => file.map(|f| s(f.strip_prefix(ws).unwrap_or(f))),
            "relativeFileDirname" => {
                file.and_then(Path::parent).map(|d| s(d.strip_prefix(ws).unwrap_or(d)))
            }
            _ => None,
        }
    }
}

/// Replace `${var}` occurrences. Unknown variables (and `${command:..}`) are left as written.
pub fn substitute_str(input: &str, ctx: &SubstContext) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find('}') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let name = &after[..end];
        match ctx.resolve(name) {
            Some(v) => out.push_str(&v),
            None => out.push_str(&rest[start..start + 3 + end]),
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

/// Substitute inside every string of a JSON value (keys untouched).
pub fn substitute(v: &Value, ctx: &SubstContext) -> Value {
    match v {
        Value::String(s) => Value::String(substitute_str(s, ctx)),
        Value::Array(a) => Value::Array(a.iter().map(|x| substitute(x, ctx)).collect()),
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), substitute(x, ctx))).collect()),
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ctx() -> SubstContext {
        let mut env = BTreeMap::new();
        env.insert("HOME".into(), "/home/u".into());
        env.insert("RUST_LOG".into(), "debug".into());
        SubstContext { workspace_folder: "/w/proj".into(), file: Some("/w/proj/src/main.rs".into()), env: Some(env) }
    }

    #[test]
    fn replaces_known_variables() {
        let c = ctx();
        assert_eq!(substitute_str("${workspaceFolder}/target", &c), "/w/proj/target");
        assert_eq!(substitute_str("${workspaceFolderBasename}", &c), "proj");
        assert_eq!(substitute_str("${file}|${fileBasename}|${fileBasenameNoExtension}", &c), "/w/proj/src/main.rs|main.rs|main");
        assert_eq!(substitute_str("${relativeFile} ${fileDirname} ${fileExtname}", &c), "src/main.rs /w/proj/src .rs");
        assert_eq!(substitute_str("${env:RUST_LOG}-${env:MISSING}-${userHome}", &c), "debug--/home/u");
    }

    #[test]
    fn leaves_unknown_and_unterminated() {
        let c = ctx();
        assert_eq!(substitute_str("${command:pick} ${nope}", &c), "${command:pick} ${nope}");
        assert_eq!(substitute_str("a ${workspaceFolder", &c), "a ${workspaceFolder");
        let no_file = SubstContext { file: None, ..ctx() };
        assert_eq!(substitute_str("${file}", &no_file), "${file}");
    }

    #[test]
    fn recurses_into_json() {
        let v = json!({"program": "${workspaceFolder}/a", "args": ["${fileBasename}", 3], "env": {"K": "${env:RUST_LOG}"}});
        let out = substitute(&v, &ctx());
        assert_eq!(out["program"], "/w/proj/a");
        assert_eq!(out["args"][0], "main.rs");
        assert_eq!(out["args"][1], 3);
        assert_eq!(out["env"]["K"], "debug");
    }
}
