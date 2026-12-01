//! Download (platform-specific `.vsix`), verify against Open VSX's sha256, extract safely.

use crate::api::{split_id, Client};
use crate::extract::extract_vsix;
use crate::http::Http;
use crate::manifest::Manifest;
use crate::platform::{host_platform, pick};
use crate::store::{Entry, Store};
use crate::{Error, Result};
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::Path;

pub const DEFAULT_MAX_BYTES: u64 = 200 * 1024 * 1024;

pub struct InstallOpts {
    /// Platform to install for; defaults to the host.
    pub host: String,
    pub version: Option<String>,
    pub max_bytes: u64,
}

impl Default for InstallOpts {
    fn default() -> Self {
        Self { host: host_platform().to_string(), version: None, max_bytes: DEFAULT_MAX_BYTES }
    }
}

struct HashWriter<W: Write> {
    inner: W,
    hash: Sha256,
}

impl<W: Write> Write for HashWriter<W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.hash.update(&buf[..n]);
        Ok(n)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

fn safe_token(s: &str) -> Result<&str> {
    if !s.is_empty() && s.len() < 64 && s.chars().all(|c| c.is_ascii_alphanumeric() || "._+-".contains(c)) && !s.starts_with('.') {
        Ok(s)
    } else {
        Err(Error::Invalid(format!("unsafe path component {s:?}")))
    }
}

/// First 64-hex token of an Open VSX `.sha256` file.
pub fn parse_sha256(body: &[u8]) -> Result<String> {
    let t = String::from_utf8_lossy(body);
    let tok = t.split_whitespace().next().unwrap_or("").to_lowercase();
    if tok.len() == 64 && tok.chars().all(|c| c.is_ascii_hexdigit()) {
        Ok(tok)
    } else {
        Err(Error::Integrity(format!("unparseable sha256 file: {:?}", t.chars().take(80).collect::<String>())))
    }
}

/// Install `ext_id` into `cache`. Runs nothing; the new entry is enabled but unapproved.
pub fn install<H: Http>(client: &Client<H>, cache: &Path, ext_id: &str, opts: &InstallOpts) -> Result<Entry> {
    split_id(ext_id)?;
    let meta = client.metadata(ext_id, opts.version.as_deref())?;
    let (platform, _) = pick(&opts.host, &meta.downloads)
        .or_else(|| (meta.downloads.is_empty()).then(|| (meta.target_platform.clone(), "")))
        .ok_or_else(|| Error::NoPlatform(format!("{ext_id} has no {} or universal build", opts.host)))?;
    let version = safe_token(&meta.version)?.to_string();
    let platform = safe_token(&platform)?.to_string();
    let pm = client.platform_metadata(ext_id, &platform, &version)?;
    let url = pm.files.download.clone().ok_or_else(|| Error::Invalid("no download link".into()))?;
    let sha_url = pm.files.sha256.clone().ok_or_else(|| Error::Integrity("registry publishes no sha256; refusing".into()))?;
    let expected = parse_sha256(&client.http().get(&sha_url, 1024)?)?;

    let declared = meta.download_sizes.get(&platform).copied();
    if declared.is_some_and(|n| n > opts.max_bytes) {
        return Err(Error::TooLarge(opts.max_bytes));
    }
    let cap = declared.map_or(opts.max_bytes, |n| (n + 1024 * 1024).min(opts.max_bytes));

    std::fs::create_dir_all(cache)?;
    let tmp = cache.join(format!(".dl-{}.vsix", std::process::id()));
    let result = fetch_verify_extract(client, &url, cap, &expected, &tmp, cache, ext_id, &version, &platform);
    let _ = std::fs::remove_file(&tmp);
    let (dir, publisher) = result?;

    let entry = Entry { id: ext_id.to_lowercase(), publisher, version, platform, dir, sha256: expected, enabled: true, approved: None };
    let mut store = Store::load(cache);
    store.extensions.insert(entry.id.clone(), entry.clone());
    store.save(cache)?;
    Ok(entry)
}

#[allow(clippy::too_many_arguments)]
fn fetch_verify_extract<H: Http>(
    client: &Client<H>,
    url: &str,
    cap: u64,
    expected: &str,
    tmp: &Path,
    cache: &Path,
    ext_id: &str,
    version: &str,
    platform: &str,
) -> Result<(String, String)> {
    let mut w = HashWriter { inner: std::fs::File::create(tmp)?, hash: Sha256::new() };
    client.http().download(url, cap, &mut w)?;
    w.flush()?;
    let got: String = w.hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if got != expected {
        return Err(Error::Integrity(format!("sha256 mismatch: expected {expected}, got {got}")));
    }
    let dir = format!("{}-{version}-{platform}", ext_id.to_lowercase());
    let fin = cache.join(&dir);
    let part = cache.join(format!("{dir}.partial"));
    let _ = std::fs::remove_dir_all(&part);
    extract_vsix(tmp, &part)?;
    let m = Manifest::load(&part)?;
    if m.id() != ext_id.to_lowercase() {
        let _ = std::fs::remove_dir_all(&part);
        return Err(Error::Invalid(format!("package.json says {} but {ext_id} was requested", m.id())));
    }
    let _ = std::fs::remove_dir_all(&fin);
    std::fs::rename(&part, &fin)?;
    Ok((dir, m.publisher))
}
