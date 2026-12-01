//! The evidence model shared by every analyzer, after REA's: observations carry
//! their source location and raw bytes, and every claim states its confidence
//! and what it does not establish.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Caps applied to every report so tool output and memory stay bounded.
pub mod caps {
    pub const MAX_FILE_BYTES: u64 = 192 * 1024 * 1024;
    pub const MAX_STRINGS: usize = 2_000;
    pub const MAX_STRING_LEN: usize = 160;
    pub const MIN_STRING_LEN: usize = 5;
    pub const MAX_IMPORTS: usize = 4_000;
    pub const MAX_EXPORTS: usize = 2_000;
    pub const MAX_FUNCTIONS: usize = 4_000;
    pub const MAX_SECTIONS: usize = 256;
    pub const MAX_FINDINGS: usize = 200;
    pub const MAX_SNIPPET: usize = 96;
    pub const MAX_ENTRIES: usize = 5_000;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TargetKind {
    Pe,
    Elf,
    MachO,
    DotNet,
    Electron,
    Apk,
    Firmware,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Confidence {
    Low,
    Medium,
    High,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Info,
    Low,
    Medium,
    High,
}

/// Where a claim comes from: a file offset or an archive member path, plus the
/// raw bytes or text found there.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Evidence {
    pub source: String,
    pub offset: Option<u64>,
    pub snippet: String,
}

impl Evidence {
    pub fn at(source: &str, offset: u64, bytes: &[u8]) -> Self {
        Self {
            source: source.into(),
            offset: Some(offset),
            snippet: snippet_of(bytes),
        }
    }
    pub fn text(source: &str, text: &str) -> Self {
        Self {
            source: source.into(),
            offset: None,
            snippet: core_kit::clip(text, caps::MAX_SNIPPET).to_string(),
        }
    }
}

/// Printable ASCII is shown as text; anything else as hex. Capped.
pub fn snippet_of(bytes: &[u8]) -> String {
    let b = &bytes[..bytes.len().min(caps::MAX_SNIPPET)];
    if !b.is_empty() && b.iter().all(|c| (0x20..0x7f).contains(c)) {
        return String::from_utf8_lossy(b).into_owned();
    }
    let hex: Vec<String> = b.iter().take(32).map(|c| format!("{c:02x}")).collect();
    hex.join(" ")
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Finding {
    pub id: String,
    pub category: String,
    pub title: String,
    pub severity: Severity,
    pub confidence: Confidence,
    pub evidence: Vec<Evidence>,
    /// What this finding does NOT establish.
    pub limitations: Vec<String>,
}

impl Finding {
    pub fn new(
        category: &str,
        title: impl Into<String>,
        severity: Severity,
        confidence: Confidence,
    ) -> Self {
        let title = title.into();
        let slug: String = title
            .chars()
            .take(48)
            .map(|c| {
                if c.is_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '-'
                }
            })
            .collect();
        Self {
            id: format!("{category}:{slug}"),
            category: category.into(),
            title,
            severity,
            confidence,
            evidence: Vec::new(),
            limitations: Vec::new(),
        }
    }
    pub fn with_evidence(mut self, e: Evidence) -> Self {
        if self.evidence.len() < 8 {
            self.evidence.push(e);
        }
        self
    }
    pub fn limited(mut self, why: &str) -> Self {
        self.limitations.push(why.into());
        self
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Section {
    pub name: String,
    pub offset: u64,
    pub size: u64,
    pub vaddr: u64,
    pub entropy: f32,
    pub flags: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Import {
    pub library: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Function {
    pub name: String,
    pub address: u64,
    pub size: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StringHit {
    pub offset: u64,
    pub text: String,
    /// "ascii" or "utf16".
    pub encoding: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Report {
    pub path: String,
    pub kind: TargetKind,
    pub size: u64,
    pub sha256: String,
    pub overview: BTreeMap<String, String>,
    pub sections: Vec<Section>,
    pub imports: Vec<Import>,
    pub exports: Vec<Function>,
    pub functions: Vec<Function>,
    pub strings: Vec<StringHit>,
    pub findings: Vec<Finding>,
    /// Members/classes/modules of container targets (APK, asar, firmware).
    pub entries: Vec<String>,
    pub limitations: Vec<String>,
    pub truncated: bool,
}

impl Report {
    pub fn new(path: &str, kind: TargetKind, size: u64) -> Self {
        Self {
            path: path.into(),
            kind,
            size,
            sha256: String::new(),
            overview: BTreeMap::new(),
            sections: Vec::new(),
            imports: Vec::new(),
            exports: Vec::new(),
            functions: Vec::new(),
            strings: Vec::new(),
            findings: Vec::new(),
            entries: Vec::new(),
            limitations: Vec::new(),
            truncated: false,
        }
    }
    pub fn set(&mut self, key: &str, value: impl ToString) {
        self.overview.insert(key.into(), value.to_string());
    }
    pub fn add(&mut self, f: Finding) {
        if self.findings.len() < caps::MAX_FINDINGS {
            self.findings.push(f);
        } else {
            self.truncated = true;
        }
    }
    pub fn push_entry(&mut self, e: String) {
        if self.entries.len() < caps::MAX_ENTRIES {
            self.entries.push(e);
        } else {
            self.truncated = true;
        }
    }
}
