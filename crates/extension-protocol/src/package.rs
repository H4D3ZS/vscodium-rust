//! The `.rs-vsix` package: a zip of Rust source (a Cargo package depending on
//! `extension-sdk`) plus `extension.toml`, whose `sha256` covers the source tree.

use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::capability::Capability;

pub const MANIFEST: &str = "extension.toml";
const MAX_FILES: usize = 2000;
const MAX_TOTAL: u64 = 64 * 1024 * 1024;
const MAX_MANIFEST: u64 = 64 * 1024;
const SKIP_DIRS: &[&str] = &["target", ".git"];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    id: String,
    version: String,
    publisher: String,
    /// Name of the binary the Cargo package builds.
    bin: String,
    sha256: String,
    name: Option<String>,
    description: Option<String>,
    #[serde(default = "star")]
    activation_events: Vec<String>,
    #[serde(default)]
    capabilities: Vec<Capability>,
}

fn star() -> Vec<String> {
    vec!["*".into()]
}

#[derive(Clone, Debug)]
pub struct Manifest {
    pub id: String,
    pub version: String,
    pub publisher: String,
    pub bin: String,
    pub name: String,
    pub description: String,
    /// sha256 of the source tree (see [`tree_hash`]).
    pub sha256: String,
    pub activation_events: Vec<String>,
    pub capabilities: BTreeSet<Capability>,
    /// sha256 of the manifest text; binds workspace approvals to this manifest.
    pub text_hash: String,
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn valid_ident(s: &str, max: usize) -> bool {
    !s.is_empty()
        && s.len() <= max
        && !s.starts_with('.')
        && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-' | b'_'))
}

impl Manifest {
    pub fn parse(text: &str) -> Result<Self, String> {
        let raw: Raw = toml::from_str(text).map_err(|e| e.to_string())?;
        if !valid_ident(&raw.id, 64) || !valid_ident(&raw.publisher, 64) {
            return Err("id and publisher use a-z 0-9 . - _ (max 64)".into());
        }
        if raw.bin.is_empty() || !raw.bin.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') {
            return Err("bin must be a plain binary name".into());
        }
        let sha = raw.sha256.to_ascii_lowercase();
        if sha.len() != 64 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("sha256 must be 64 hex characters".into());
        }
        Ok(Self {
            name: raw.name.unwrap_or_else(|| raw.id.clone()),
            description: raw.description.unwrap_or_default(),
            id: raw.id,
            version: raw.version,
            publisher: raw.publisher,
            bin: raw.bin,
            sha256: sha,
            activation_events: raw.activation_events,
            capabilities: raw.capabilities.into_iter().collect(),
            text_hash: sha256_hex(text.as_bytes()),
        })
    }

    pub fn load(dir: &Path) -> Result<Self, String> {
        let path = dir.join(MANIFEST);
        let len = std::fs::metadata(&path).map_err(|e| format!("{}: {e}", path.display()))?.len();
        if len > MAX_MANIFEST {
            return Err("extension.toml too large".into());
        }
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::parse(&text)
    }
}

/// Source files under `dir` as sorted `(relative path with '/', absolute path)`,
/// skipping `target/`, `.git/` and the root `extension.toml`. Symlinks are refused.
fn source_files(dir: &Path) -> Result<Vec<(String, PathBuf)>, String> {
    fn walk(root: &Path, cur: &Path, out: &mut Vec<(String, PathBuf)>) -> Result<(), String> {
        for entry in std::fs::read_dir(cur).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let path = entry.path();
            let ty = entry.file_type().map_err(|e| e.to_string())?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let rel = path.strip_prefix(root).map_err(|e| e.to_string())?.to_string_lossy().replace('\\', "/");
            if ty.is_symlink() {
                return Err(format!("symlink not allowed in an extension: {rel}"));
            }
            if ty.is_dir() {
                if !(cur == root && SKIP_DIRS.contains(&name.as_str())) {
                    walk(root, &path, out)?;
                }
            } else if rel != MANIFEST {
                out.push((rel, path));
            }
            if out.len() > MAX_FILES {
                return Err("too many files".into());
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out)?;
    out.sort();
    Ok(out)
}

/// Hash of every source file (path and bytes), independent of timestamps and order.
pub fn tree_hash(dir: &Path) -> Result<String, String> {
    let mut h = Sha256::new();
    let mut total = 0u64;
    for (rel, path) in source_files(dir)? {
        let bytes = std::fs::read(&path).map_err(|e| format!("{rel}: {e}"))?;
        total += bytes.len() as u64;
        if total > MAX_TOTAL {
            return Err("source tree too large".into());
        }
        h.update((rel.len() as u64).to_le_bytes());
        h.update(rel.as_bytes());
        h.update((bytes.len() as u64).to_le_bytes());
        h.update(&bytes);
    }
    Ok(hex::encode(h.finalize()))
}

/// Replaces (or appends) the `sha256 = ` line of a manifest.
fn with_sha(text: &str, sha: &str) -> String {
    let mut found = false;
    let mut lines: Vec<String> = text
        .lines()
        .map(|l| {
            if l.trim_start().starts_with("sha256") && l.contains('=') {
                found = true;
                format!("sha256 = \"{sha}\"")
            } else {
                l.to_string()
            }
        })
        .collect();
    if !found {
        lines.push(format!("sha256 = \"{sha}\""));
    }
    lines.join("\n") + "\n"
}

/// Zips `dir` into a `.rs-vsix`, writing the real source hash into the packed manifest.
pub fn pack(dir: &Path, out: &Path) -> Result<Manifest, String> {
    let text = std::fs::read_to_string(dir.join(MANIFEST)).map_err(|e| format!("{MANIFEST}: {e}"))?;
    let packed_text = with_sha(&text, &tree_hash(dir)?);
    let manifest = Manifest::parse(&packed_text)?;
    let file = std::fs::File::create(out).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    zip.start_file(MANIFEST, opts).map_err(|e| e.to_string())?;
    zip.write_all(packed_text.as_bytes()).map_err(|e| e.to_string())?;
    for (rel, path) in source_files(dir)? {
        zip.start_file(rel, opts).map_err(|e| e.to_string())?;
        zip.write_all(&std::fs::read(path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    }
    zip.finish().map_err(|e| e.to_string())?;
    Ok(manifest)
}

/// Unpacks a `.rs-vsix` into `dest` (created), refusing path escapes, symlinks and oversize archives.
/// Does not verify the hash; call [`verify`] on the result.
pub fn unpack(archive: &Path, dest: &Path) -> Result<(), String> {
    let file = std::fs::File::open(archive).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    if zip.len() > MAX_FILES {
        return Err("too many files".into());
    }
    std::fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    let mut total = 0u64;
    for i in 0..zip.len() {
        let entry = zip.by_index(i).map_err(|e| e.to_string())?;
        if entry.is_dir() {
            continue;
        }
        let rel = entry.enclosed_name().ok_or("unsafe path in archive")?;
        if rel.components().any(|c| !matches!(c, Component::Normal(_))) || entry.is_symlink() {
            return Err(format!("unsafe entry {}", rel.display()));
        }
        let target = dest.join(&rel);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut data = Vec::new();
        entry.take(MAX_TOTAL + 1).read_to_end(&mut data).map_err(|e| e.to_string())?;
        total += data.len() as u64;
        if total > MAX_TOTAL {
            return Err("archive too large".into());
        }
        std::fs::write(target, data).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Copies the source tree (and `extension.toml`) from `src` to `dst`.
pub fn copy_tree(src: &Path, dst: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dst).map_err(|e| e.to_string())?;
    std::fs::copy(src.join(MANIFEST), dst.join(MANIFEST)).map_err(|e| format!("{MANIFEST}: {e}"))?;
    for (rel, path) in source_files(src)? {
        let target = dst.join(&rel);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::copy(&path, &target).map_err(|e| format!("{rel}: {e}"))?;
    }
    Ok(())
}

/// Loads the manifest in `dir` and checks its `sha256` against the actual source.
pub fn verify(dir: &Path) -> Result<Manifest, String> {
    let m = Manifest::load(dir)?;
    let actual = tree_hash(dir)?;
    if actual != m.sha256 {
        return Err(format!("source sha256 mismatch (manifest {}, actual {actual}); refusing to use it", m.sha256));
    }
    Ok(m)
}
