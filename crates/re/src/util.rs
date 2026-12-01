//! Small shared helpers: entropy, string carving, digests, bounds-safe reads.

use crate::model::{caps, StringHit};
use sha2::{Digest, Sha256};

pub fn sha256_hex(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

/// Shannon entropy in bits per byte (0.0 to 8.0).
pub fn entropy(data: &[u8]) -> f32 {
    if data.is_empty() {
        return 0.0;
    }
    let mut counts = [0u64; 256];
    for b in data {
        counts[*b as usize] += 1;
    }
    let n = data.len() as f64;
    let e: f64 = counts
        .iter()
        .filter(|c| **c > 0)
        .map(|c| {
            let p = *c as f64 / n;
            -p * p.log2()
        })
        .sum();
    e as f32
}

pub fn slice(data: &[u8], off: u64, len: u64) -> &[u8] {
    let start = (off as usize).min(data.len());
    let end = start.saturating_add(len as usize).min(data.len());
    &data[start..end]
}

pub fn u16le(d: &[u8], o: usize) -> Option<u16> {
    d.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]]))
}

pub fn u32le(d: &[u8], o: usize) -> Option<u32> {
    d.get(o..o.checked_add(4)?)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

pub fn u32be(d: &[u8], o: usize) -> Option<u32> {
    d.get(o..o.checked_add(4)?)
        .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

fn printable(b: u8) -> bool {
    (0x20..0x7f).contains(&b) || b == b'\t'
}

/// Carve ASCII and UTF-16LE strings from `data` (offsets are `base + index`).
/// Stops at `MAX_STRINGS` entries in `out`; returns true if the cap was hit.
pub fn carve_strings(data: &[u8], base: u64, out: &mut Vec<StringHit>) -> bool {
    let mut i = 0;
    while i < data.len() {
        if out.len() >= caps::MAX_STRINGS {
            return true;
        }
        if printable(data[i]) {
            let start = i;
            while i < data.len() && printable(data[i]) {
                i += 1;
            }
            // UTF-16LE text looks like `a\0b\0`: the ASCII run is length 1.
            if i - start >= caps::MIN_STRING_LEN {
                push(out, base + start as u64, &data[start..i], "ascii");
            } else if i - start == 1 && data.get(i) == Some(&0) {
                i = carve_utf16(data, start, base, out);
            }
        } else {
            i += 1;
        }
    }
    false
}

fn carve_utf16(data: &[u8], start: usize, base: u64, out: &mut Vec<StringHit>) -> usize {
    let mut chars = Vec::new();
    let mut i = start;
    while i + 1 < data.len()
        && printable(data[i])
        && data[i + 1] == 0
        && chars.len() < caps::MAX_STRING_LEN
    {
        chars.push(data[i]);
        i += 2;
    }
    if chars.len() >= caps::MIN_STRING_LEN {
        push(out, base + start as u64, &chars, "utf16");
    }
    i.max(start + 1)
}

fn push(out: &mut Vec<StringHit>, offset: u64, bytes: &[u8], enc: &str) {
    let b = &bytes[..bytes.len().min(caps::MAX_STRING_LEN)];
    out.push(StringHit {
        offset,
        text: String::from_utf8_lossy(b).into_owned(),
        encoding: enc.into(),
    });
}

/// Case-insensitive substring search for needles (ASCII), first hit offset.
pub fn find_ci(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() {
        return None;
    }
    hay.windows(needle.len())
        .position(|w| w.eq_ignore_ascii_case(needle))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entropy_bounds() {
        assert_eq!(entropy(&[0u8; 64]), 0.0);
        let all: Vec<u8> = (0..=255).collect();
        assert!((entropy(&all) - 8.0).abs() < 0.01);
    }

    #[test]
    fn carves_ascii_and_utf16() {
        let mut d = b"\x01\x02hello world\x00".to_vec();
        for c in "wide str".chars() {
            d.push(c as u8);
            d.push(0);
        }
        let mut out = Vec::new();
        carve_strings(&d, 100, &mut out);
        assert_eq!(out[0].text, "hello world");
        assert_eq!(out[0].offset, 102);
        assert!(out
            .iter()
            .any(|s| s.encoding == "utf16" && s.text == "wide str"));
    }
}
