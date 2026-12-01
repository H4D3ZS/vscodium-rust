//! `.vscode/launch.json` parsing (JSON with comments and trailing commas).

use crate::error::Result;
use serde_json::{Map, Value};
use std::path::Path;

/// One configuration. Everything beyond the common fields stays in `raw`
/// and is forwarded to the adapter untouched.
#[derive(Clone, Debug, PartialEq)]
pub struct LaunchConfig {
    pub name: String,
    /// Adapter type: `lldb`, `codelldb`, `python`, `debugpy`, `node`, `pwa-node`, `go`...
    pub kind: String,
    /// `launch` or `attach`.
    pub request: String,
    pub program: Option<String>,
    pub args: Vec<String>,
    pub cwd: Option<String>,
    pub env: Map<String, Value>,
    pub pre_launch_task: Option<String>,
    pub raw: Value,
}

/// Remove `//` and `/* */` comments and trailing commas, leaving strings intact.
pub fn strip_jsonc(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let (mut in_str, mut esc) = (false, false);
    let mut it = src.chars().peekable();
    while let Some(c) = it.next() {
        if in_str {
            out.push(c);
            match (esc, c) {
                (true, _) => esc = false,
                (false, '\\') => esc = true,
                (false, '"') => in_str = false,
                _ => {}
            }
            continue;
        }
        match (c, it.peek()) {
            ('"', _) => {
                in_str = true;
                out.push(c);
            }
            ('/', Some('/')) => {
                while it.peek().is_some_and(|&n| n != '\n') {
                    it.next();
                }
            }
            ('/', Some('*')) => {
                it.next();
                let mut prev = ' ';
                for n in it.by_ref() {
                    if prev == '*' && n == '/' {
                        break;
                    }
                    prev = n;
                }
            }
            _ => out.push(c),
        }
    }
    strip_trailing_commas(&out)
}

fn strip_trailing_commas(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let (mut in_str, mut esc) = (false, false);
    for (i, &c) in chars.iter().enumerate() {
        if in_str {
            match (esc, c) {
                (true, _) => esc = false,
                (false, '\\') => esc = true,
                (false, '"') => in_str = false,
                _ => {}
            }
        } else if c == '"' {
            in_str = true;
        } else if c == ',' {
            let next = chars[i + 1..].iter().find(|x| !x.is_whitespace());
            if matches!(next, Some('}') | Some(']')) {
                continue;
            }
        }
        out.push(c);
    }
    out
}

/// Parse launch.json text into its configurations.
pub fn parse(text: &str) -> Result<Vec<LaunchConfig>> {
    let v: Value = serde_json::from_str(&strip_jsonc(text))?;
    let list = v.get("configurations").and_then(Value::as_array).cloned().unwrap_or_default();
    Ok(list.into_iter().filter_map(config_from).collect())
}

fn config_from(raw: Value) -> Option<LaunchConfig> {
    let s = |k: &str| raw.get(k).and_then(Value::as_str).map(str::to_string);
    Some(LaunchConfig {
        name: s("name")?,
        kind: s("type")?,
        request: s("request").unwrap_or_else(|| "launch".into()),
        program: s("program"),
        args: raw
            .get("args")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
            .unwrap_or_default(),
        cwd: s("cwd"),
        env: raw.get("env").and_then(Value::as_object).cloned().unwrap_or_default(),
        pre_launch_task: s("preLaunchTask"),
        raw,
    })
}

/// Read `<workspace>/.vscode/launch.json`; a missing file is an empty list.
pub fn load(workspace: &Path) -> Result<Vec<LaunchConfig>> {
    let p = workspace.join(".vscode").join("launch.json");
    match core_kit::read_text_capped(&p, 1024 * 1024) {
        Ok(t) => parse(&t),
        Err(_) => Ok(Vec::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
      // comment
      "version": "0.2.0",
      "configurations": [
        {
          "name": "Debug app", /* inline */ "type": "lldb", "request": "launch",
          "program": "${workspaceFolder}/target/debug/app", "args": ["--x", "a//b"],
          "cwd": "${workspaceFolder}", "env": {"A": "1"},
        },
        { "name": "attach", "type": "python", "request": "attach", "connect": {"port": 5678}, },
        { "type": "node" }
      ],
    }"#;

    #[test]
    fn parses_common_fields_and_skips_nameless() {
        let c = parse(SAMPLE).unwrap();
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].name, "Debug app");
        assert_eq!(c[0].kind, "lldb");
        assert_eq!(c[0].args, vec!["--x", "a//b"]);
        assert_eq!(c[0].env["A"], "1");
        assert_eq!(c[1].request, "attach");
        assert_eq!(c[1].raw["connect"]["port"], 5678);
    }

    #[test]
    fn strip_keeps_strings_with_comment_markers() {
        let out = strip_jsonc(r#"{"u": "http://x/*y*/", "a": [1,2,],}"#);
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["u"], "http://x/*y*/");
        assert_eq!(v["a"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn missing_file_is_empty() {
        assert!(load(Path::new("/nonexistent-ws-xyz")).unwrap().is_empty());
    }
}
