//! Electron `.asar` archives, read in memory only: nothing is written to disk,
//! every path is validated, and header size, entry count, depth and per-file
//! reads are capped.

use serde_json::Value;

const MAX_HEADER: usize = 16 * 1024 * 1024;
const MAX_ENTRIES: usize = 50_000;
const MAX_DEPTH: usize = 40;
pub const MAX_READ: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct AsarEntry {
    pub path: String,
    pub size: u64,
    /// Absolute file offset of the content (valid only when `!unpacked`).
    pub offset: u64,
    /// Stored outside the archive in `<name>.asar.unpacked`.
    pub unpacked: bool,
}

pub struct Asar<'a> {
    data: &'a [u8],
    pub entries: Vec<AsarEntry>,
    pub truncated: bool,
}

fn header_bounds(d: &[u8]) -> Option<(usize, usize, usize)> {
    let pickle = crate::util::u32le(d, 0)?;
    let hsize = crate::util::u32le(d, 4)? as usize;
    let jlen = crate::util::u32le(d, 12)? as usize;
    (pickle == 4 && (8..=MAX_HEADER).contains(&hsize) && jlen <= hsize && 16 + jlen <= d.len())
        .then_some((16, jlen, 8 + hsize))
}

pub fn looks_like_asar(d: &[u8]) -> bool {
    header_bounds(d).is_some_and(|(s, l, _)| d[s..s + l].starts_with(b"{\"files\""))
}

fn safe_name(n: &str) -> bool {
    !n.is_empty() && n != "." && n != ".." && !n.contains(['/', '\\', '\0'])
}

impl<'a> Asar<'a> {
    pub fn parse(data: &'a [u8]) -> Result<Self, String> {
        let (start, len, base) = header_bounds(data).ok_or("not an asar header")?;
        let json: Value = serde_json::from_slice(&data[start..start + len])
            .map_err(|e| format!("asar header JSON: {e}"))?;
        let mut a = Asar {
            data,
            entries: Vec::new(),
            truncated: false,
        };
        let files = json.get("files").ok_or("asar header has no files")?;
        a.walk(files, "", base as u64, 0);
        Ok(a)
    }

    fn walk(&mut self, files: &Value, prefix: &str, base: u64, depth: usize) {
        let Some(map) = files.as_object() else { return };
        if depth > MAX_DEPTH {
            self.truncated = true;
            return;
        }
        for (name, node) in map {
            if self.entries.len() >= MAX_ENTRIES {
                self.truncated = true;
                return;
            }
            if !safe_name(name) {
                continue; // a traversal-style member name is dropped, never joined
            }
            let path = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            if let Some(sub) = node.get("files") {
                self.walk(sub, &path, base, depth + 1);
                continue;
            }
            let size = node.get("size").and_then(Value::as_u64).unwrap_or(0);
            let off: u64 = node
                .get("offset")
                .and_then(Value::as_str)
                .and_then(|s| s.parse().ok())
                .unwrap_or(0);
            let unpacked = node
                .get("unpacked")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            self.entries.push(AsarEntry {
                path,
                size,
                offset: base.saturating_add(off),
                unpacked,
            });
        }
    }

    /// Bytes of one packed file, capped at `MAX_READ`; `None` if unpacked or out of range.
    pub fn read(&self, e: &AsarEntry) -> Option<&'a [u8]> {
        if e.unpacked {
            return None;
        }
        let start = usize::try_from(e.offset).ok()?;
        let end = start.checked_add(usize::try_from(e.size).ok()?.min(MAX_READ))?;
        self.data.get(start..end)
    }

    pub fn find(&self, path: &str) -> Option<&AsarEntry> {
        self.entries.iter().find(|e| e.path == path)
    }
}

/// Test helper and format reference: build an asar from (path, content) pairs.
pub fn build(files: &[(&str, &str)]) -> Vec<u8> {
    let mut tree = serde_json::Map::new();
    let mut body = Vec::new();
    for (path, content) in files {
        let mut cur = &mut tree;
        let parts: Vec<&str> = path.split('/').collect();
        for dir in &parts[..parts.len() - 1] {
            let node = cur
                .entry(dir.to_string())
                .or_insert_with(|| serde_json::json!({ "files": {} }));
            cur = node
                .get_mut("files")
                .and_then(Value::as_object_mut)
                .expect("dir node");
        }
        let node = serde_json::json!({ "size": content.len(), "offset": body.len().to_string() });
        cur.insert(parts[parts.len() - 1].to_string(), node);
        body.extend_from_slice(content.as_bytes());
    }
    let json = serde_json::to_vec(&serde_json::json!({ "files": tree })).expect("json");
    let padded = (json.len() + 3) & !3;
    let mut out = Vec::new();
    out.extend_from_slice(&4u32.to_le_bytes());
    out.extend_from_slice(&((padded + 8) as u32).to_le_bytes());
    out.extend_from_slice(&((padded + 4) as u32).to_le_bytes());
    out.extend_from_slice(&(json.len() as u32).to_le_bytes());
    out.extend_from_slice(&json);
    out.resize(16 + padded, 0);
    out.extend_from_slice(&body);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_traversal_is_dropped() {
        let a = build(&[("package.json", "{\"main\":\"m.js\"}"), ("lib/m.js", "x")]);
        assert!(looks_like_asar(&a));
        let p = Asar::parse(&a).unwrap();
        assert_eq!(p.entries.len(), 2);
        let e = p.find("lib/m.js").unwrap();
        assert_eq!(p.read(e).unwrap(), b"x");
        let evil = build(&[("..", "bad"), ("ok", "y")]);
        assert_eq!(Asar::parse(&evil).unwrap().entries.len(), 1);
    }

    #[test]
    fn out_of_range_offset_reads_none() {
        let mut a = build(&[("a.js", "abc")]);
        a.truncate(a.len() - 2);
        let p = Asar::parse(&a).unwrap();
        assert!(p.read(&p.entries[0]).is_none());
    }
}
