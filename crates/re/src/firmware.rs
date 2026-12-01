//! Firmware blobs: a binwalk-style signature scan for embedded archives,
//! compressed streams and filesystems, plus entropy regions. Pure Rust,
//! single pass, capped; nothing is extracted or executed.

use crate::analyzer::Analyzer;
use crate::model::{caps, Confidence, Evidence, Finding, Report, Section, Severity, TargetKind};
use crate::util::{carve_strings, entropy, slice};

pub struct Firmware;

/// (name, magic, offset of the magic inside the structure, severity)
const SIGS: &[(&str, &[u8], usize, Severity)] = &[
    ("gzip stream", b"\x1f\x8b\x08", 0, Severity::Info),
    ("bzip2 stream", b"BZh", 0, Severity::Info),
    ("xz stream", b"\xfd7zXZ\x00", 0, Severity::Info),
    ("zstd stream", b"\x28\xb5\x2f\xfd", 0, Severity::Info),
    ("7-zip archive", b"7z\xbc\xaf\x27\x1c", 0, Severity::Info),
    ("zip archive", b"PK\x03\x04", 0, Severity::Info),
    ("rar archive", b"Rar!\x1a\x07", 0, Severity::Info),
    ("tar archive", b"ustar", 257, Severity::Info),
    ("cpio archive (newc)", b"070701", 0, Severity::Info),
    ("squashfs filesystem (LE)", b"hsqs", 0, Severity::Info),
    ("squashfs filesystem (BE)", b"sqsh", 0, Severity::Info),
    ("cramfs filesystem", b"\x45\x3d\xcd\x28", 0, Severity::Info),
    ("romfs filesystem", b"-rom1fs-", 0, Severity::Info),
    ("UBI image", b"UBI#", 0, Severity::Info),
    ("UBIFS node", b"\x31\x18\x10\x06", 0, Severity::Info),
    ("ext2/3/4 filesystem", b"\x53\xef", 0x438, Severity::Info),
    ("ISO 9660 volume", b"CD001", 0x8001, Severity::Info),
    ("U-Boot uImage", b"\x27\x05\x19\x56", 0, Severity::Info),
    ("Android boot image", b"ANDROID!", 0, Severity::Info),
    ("Device tree blob", b"\xd0\x0d\xfe\xed", 0, Severity::Info),
    ("ELF executable", b"\x7fELF", 0, Severity::Info),
    (
        "Microsoft cabinet",
        b"MSCF\x00\x00\x00\x00",
        0,
        Severity::Info,
    ),
    (
        "RSA private key (PEM)",
        b"-----BEGIN RSA PRIVATE KEY-----",
        0,
        Severity::High,
    ),
    (
        "OpenSSH private key (PEM)",
        b"-----BEGIN OPENSSH PRIVATE KEY-----",
        0,
        Severity::High,
    ),
    (
        "EC private key (PEM)",
        b"-----BEGIN EC PRIVATE KEY-----",
        0,
        Severity::High,
    ),
    (
        "X.509 certificate (PEM)",
        b"-----BEGIN CERTIFICATE-----",
        0,
        Severity::Info,
    ),
];

const MAX_HITS: usize = 400;
const MAX_PER_SIG: usize = 40;
const BLOCK: usize = 4096;

impl Analyzer for Firmware {
    fn name(&self) -> &'static str {
        "firmware"
    }
    fn kind(&self) -> TargetKind {
        TargetKind::Firmware
    }
    /// Accepts anything: it is the fallback after the structured analyzers.
    fn detect(&self, _data: &[u8]) -> bool {
        true
    }
    fn analyze(&self, path: &str, data: &[u8]) -> Result<Report, String> {
        let mut r = Report::new(path, TargetKind::Firmware, data.len() as u64);
        let hits = scan(data);
        r.set("signature_hits", hits.len());
        r.set("overall_entropy", format!("{:.2}", entropy(data)));
        for h in &hits {
            r.push_entry(format!("{:#010x}: {}", h.0, h.1));
            let first = h.0 == 0;
            let conf = if first {
                Confidence::High
            } else {
                Confidence::Medium
            };
            let f = Finding::new("signature", format!("{} at {:#x}", h.1, h.0), h.2, conf)
                .with_evidence(Evidence::at("file", h.0, slice(data, h.0, 24)))
                .limited("a magic-number match; the structure is not validated beyond that and may be a false positive");
            r.add(f);
        }
        entropy_regions(&mut r, data);
        r.truncated |= carve_strings(data, 0, &mut r.strings);
        r.limitations
            .push("signature scan only: nothing was decompressed, mounted or unpacked".into());
        if hits.is_empty() {
            r.limitations.push("no known signatures found; the blob may be encrypted, compressed with an unknown scheme, or a raw flash dump".into());
        }
        Ok(r)
    }
}

/// Reject common false positives for short magics.
fn plausible(name: &str, at: &[u8]) -> bool {
    match name {
        "gzip stream" => {
            at.get(3).is_some_and(|f| f & 0xe0 == 0)
                && at.get(8).is_some_and(|x| matches!(x, 0 | 2 | 4))
        }
        "bzip2 stream" => {
            at.get(3).is_some_and(|c| (b'1'..=b'9').contains(c)) && at.get(4..10) == Some(b"1AY&SY")
        }
        "zip archive" => at.get(4).is_some_and(|v| *v <= 63),
        _ => true,
    }
}

fn scan(data: &[u8]) -> Vec<(u64, &'static str, Severity)> {
    let mut by_first: [Vec<usize>; 256] = std::array::from_fn(|_| Vec::new());
    for (i, (_, magic, _, _)) in SIGS.iter().enumerate() {
        by_first[magic[0] as usize].push(i);
    }
    let mut counts = vec![0usize; SIGS.len()];
    let mut hits = Vec::new();
    for (pos, b) in data.iter().enumerate() {
        for &i in &by_first[*b as usize] {
            let (name, magic, inner, sev) = SIGS[i];
            if pos < inner || counts[i] >= MAX_PER_SIG || !data[pos..].starts_with(magic) {
                continue;
            }
            let start = pos - inner;
            if inner > 0 && start % 512 != 0 && name != "tar archive" {
                continue; // filesystems with inner magics start on sector boundaries
            }
            if plausible(name, &data[pos..]) {
                counts[i] += 1;
                hits.push((start as u64, name, sev));
            }
        }
        if hits.len() >= MAX_HITS {
            break;
        }
    }
    hits.sort_by_key(|h| h.0);
    hits
}

/// Contiguous runs of blocks with entropy above 7.5 (encrypted or compressed).
fn entropy_regions(r: &mut Report, data: &[u8]) {
    let mut run: Option<(usize, usize)> = None;
    let mut regions = Vec::new();
    for (i, block) in data.chunks(BLOCK).enumerate() {
        let hot = block.len() == BLOCK && entropy(block) > 7.5;
        run = match (run, hot) {
            (Some((s, _)), true) => Some((s, i)),
            (None, true) => Some((i, i)),
            (Some(done), false) => {
                regions.push(done);
                None
            }
            (None, false) => None,
        };
    }
    regions.extend(run);
    for (s, e) in regions
        .into_iter()
        .filter(|(s, e)| e - s >= 3)
        .take(caps::MAX_SECTIONS)
    {
        let (off, size) = ((s * BLOCK) as u64, ((e - s + 1) * BLOCK) as u64);
        r.sections.push(Section {
            name: "high-entropy".into(),
            offset: off,
            size,
            vaddr: 0,
            entropy: entropy(slice(data, off, size)),
            flags: String::new(),
        });
    }
    if !r.sections.is_empty() {
        let f = Finding::new(
            "entropy",
            "High-entropy regions",
            Severity::Low,
            Confidence::Medium,
        )
        .with_evidence(Evidence::text(
            "entropy blocks",
            &format!(
                "{} region(s) above 7.5 bits/byte, first at {:#x}",
                r.sections.len(),
                r.sections[0].offset
            ),
        ))
        .limited("compressed and encrypted data are indistinguishable by entropy alone");
        r.add(f);
    }
}
