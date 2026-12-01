//! Tiny transport seam so the client is testable offline.

use crate::{Error, Result};
use std::io::{Read, Write};

pub trait Http {
    /// GET a small body (API JSON, sha256 text), capped at `cap` bytes.
    fn get(&self, url: &str, cap: u64) -> Result<Vec<u8>>;
    /// Stream a GET into `out`, failing once more than `cap` bytes arrive. Returns bytes written.
    fn download(&self, url: &str, cap: u64, out: &mut dyn Write) -> Result<u64>;
}

pub struct Reqwest {
    client: reqwest::blocking::Client,
}

impl Reqwest {
    pub fn new() -> Result<Self> {
        let client = reqwest::blocking::Client::builder()
            .user_agent("vscodium-rust-openvsx/0.1")
            .timeout(std::time::Duration::from_secs(600))
            .redirect(reqwest::redirect::Policy::limited(5))
            .build()
            .map_err(|e| Error::Http(e.to_string()))?;
        Ok(Self { client })
    }

    fn open(&self, url: &str, cap: u64) -> Result<reqwest::blocking::Response> {
        if !url.starts_with("https://") {
            return Err(Error::Http(format!("refusing non-https url {url}")));
        }
        let resp = self.client.get(url).send().map_err(|e| Error::Http(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(Error::Http(format!("{url} -> {}", resp.status())));
        }
        if resp.content_length().is_some_and(|n| n > cap) {
            return Err(Error::TooLarge(cap));
        }
        Ok(resp)
    }
}

impl Http for Reqwest {
    fn get(&self, url: &str, cap: u64) -> Result<Vec<u8>> {
        let mut buf = Vec::new();
        self.download_into(url, cap, &mut buf)?;
        Ok(buf)
    }

    fn download(&self, url: &str, cap: u64, out: &mut dyn Write) -> Result<u64> {
        self.download_into(url, cap, out)
    }
}

impl Reqwest {
    fn download_into(&self, url: &str, cap: u64, out: &mut dyn Write) -> Result<u64> {
        let resp = self.open(url, cap)?;
        copy_capped(resp, out, cap)
    }
}

/// Copy at most `cap` bytes; one byte more is an error.
pub fn copy_capped(mut src: impl Read, out: &mut dyn Write, cap: u64) -> Result<u64> {
    let mut buf = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = src.read(&mut buf).map_err(|e| Error::Http(e.to_string()))?;
        if n == 0 {
            return Ok(total);
        }
        total += n as u64;
        if total > cap {
            return Err(Error::TooLarge(cap));
        }
        out.write_all(&buf[..n])?;
    }
}
