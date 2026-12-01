//! Size-capped JSONL evidence under `.opencyber/evidence/<engagement>/`.

use super::engagement::is_valid_id;
use serde_json::{json, Value};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

pub const MAX_RESULT_BYTES: usize = 64 * 1024;
const MAX_ARGS_BYTES: usize = 8 * 1024;
pub const MAX_FILE_BYTES: u64 = 5 * 1024 * 1024;
/// `evidence.jsonl` plus this many rotated files are kept.
pub const ROTATIONS: u32 = 3;
const TAIL_BYTES: u64 = 256 * 1024;
const FILE_NAME: &str = "evidence.jsonl";
const UNASSIGNED: &str = "unassigned";
const SECRET_HEADERS: &[&str] = &[
    "authorization",
    "cookie",
    "proxy-authorization",
    "x-api-key",
];

pub fn dir(workspace: &Path, engagement_id: &str) -> PathBuf {
    let id = if is_valid_id(engagement_id) {
        engagement_id
    } else {
        UNASSIGNED
    };
    workspace.join(".opencyber").join("evidence").join(id)
}

/// The result envelope inside an MCP `tools/call` response.
pub fn envelope_of(response: &Value) -> Value {
    if let Some(structured) = response.get("structuredContent").filter(|v| !v.is_null()) {
        return structured.clone();
    }
    response["content"][0]["text"]
        .as_str()
        .map(|text| serde_json::from_str(text).unwrap_or_else(|_| text.into()))
        .unwrap_or_else(|| response.clone())
}

pub fn outcome_of(response: &Value) -> &'static str {
    let failed = response["isError"].as_bool() == Some(true)
        || envelope_of(response)["ok"].as_bool() == Some(false);
    if failed {
        "error"
    } else {
        "ok"
    }
}

fn is_secret_header(name: &str) -> bool {
    SECRET_HEADERS
        .iter()
        .any(|h| name.trim().eq_ignore_ascii_case(h))
}

/// Strips credentials from request arguments (headers object or `-H` argv).
fn redact(args: &Value) -> Value {
    match args {
        Value::Object(map) => map
            .iter()
            .map(|(k, v)| match is_secret_header(k) {
                true => (k.clone(), json!("[redacted]")),
                false => (k.clone(), redact(v)),
            })
            .collect::<serde_json::Map<_, _>>()
            .into(),
        Value::Array(items) => items.iter().map(redact).collect(),
        Value::String(s) => {
            let line = s.strip_prefix("-H=").unwrap_or(s);
            match line.split_once(':') {
                Some((name, _)) if is_secret_header(name) => json!(format!("{name}: [redacted]")),
                _ => args.clone(),
            }
        }
        other => other.clone(),
    }
}

/// Keeps `value` if it serializes within `max`, else a truncated preview.
fn cap(value: Value, max: usize) -> (Value, bool) {
    let text = value.to_string();
    if text.len() <= max {
        return (value, false);
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    (
        json!({ "original_bytes": text.len(), "preview": &text[..end] }),
        true,
    )
}

/// Evidence paths must not be redirected elsewhere through a symlink.
fn refuse_symlinks(workspace: &Path, path: &Path) -> io::Result<()> {
    let linked = path.ancestors().take_while(|p| *p != workspace).any(|p| {
        p.symlink_metadata()
            .is_ok_and(|m| m.file_type().is_symlink())
    });
    match linked {
        true => Err(io::Error::other("evidence path contains a symlink")),
        false => Ok(()),
    }
}

fn rotate(dir: &Path) -> io::Result<()> {
    let name = |n: u32| match n {
        0 => dir.join(FILE_NAME),
        n => dir.join(format!("evidence.{n}.jsonl")),
    };
    for n in (0..ROTATIONS).rev() {
        if name(n).exists() {
            std::fs::rename(name(n), name(n + 1))?;
        }
    }
    Ok(())
}

pub fn append(workspace: &Path, engagement_id: &str, record: &Value) -> io::Result<PathBuf> {
    let dir = dir(workspace, engagement_id);
    let path = dir.join(FILE_NAME);
    refuse_symlinks(workspace, &path)?;
    std::fs::create_dir_all(&dir)?;
    // Evidence holds target data and possibly secrets: keep it out of git.
    let ignore = workspace.join(".opencyber").join(".gitignore");
    if !ignore.exists() {
        std::fs::write(ignore, "evidence/\n")?;
    }
    let line = format!("{record}\n");
    let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    if size > 0 && size + line.len() as u64 > MAX_FILE_BYTES {
        rotate(&dir)?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(&path)?.write_all(line.as_bytes())?;
    Ok(path)
}

/// Builds and appends one record. Returns false if it could not be saved.
pub fn record(
    workspace: &Path,
    engagement_id: &str,
    tool: &str,
    outcome: &str,
    args: &Value,
    result: &Value,
) -> bool {
    let (arguments, args_cut) = cap(redact(args), MAX_ARGS_BYTES);
    let (result, result_cut) = cap(result.clone(), MAX_RESULT_BYTES);
    let entry = json!({
        "timestamp": chrono::Utc::now().to_rfc3339(),
        "engagement_id": engagement_id,
        "tool": tool,
        "outcome": outcome,
        "arguments": arguments,
        "result": result,
        "truncated": args_cut || result_cut,
    });
    append(workspace, engagement_id, &entry)
        .map_err(|e| eprintln!("[opencyber] evidence not saved: {e}"))
        .is_ok()
}

/// Newest first, reading only the tail of the current file.
pub fn recent(workspace: &Path, engagement_id: &str, limit: usize) -> Vec<Value> {
    let path = dir(workspace, engagement_id).join(FILE_NAME);
    let read_tail = || -> io::Result<Vec<u8>> {
        refuse_symlinks(workspace, &path)?;
        let mut file = std::fs::File::open(&path)?;
        let start = file.metadata()?.len().saturating_sub(TAIL_BYTES);
        file.seek(SeekFrom::Start(start))?;
        let mut tail = Vec::new();
        file.read_to_end(&mut tail)?;
        Ok(tail)
    };
    let tail = read_tail().unwrap_or_default();
    String::from_utf8_lossy(&tail)
        .lines()
        .rev()
        .filter_map(|line| serde_json::from_str(line).ok())
        .take(limit)
        .collect()
}
