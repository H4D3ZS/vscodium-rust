//! Versioned, length-prefixed binary protocol between the IDE and one
//! extension process, carried over the child's stdin/stdout pipes.
//!
//! Frame = `u32` little-endian length + postcard-encoded [`Frame`]. The
//! extension sends `Hello` first; the host answers `Welcome` or `Reject`.
//! Afterwards either side sends `Req` and the other answers with the same id.

use std::io::{self, Read, Write};

use serde::{Deserialize, Serialize};

/// Bump on any incompatible change to the types in this file.
pub const PROTOCOL_VERSION: u32 = 1;
/// Largest frame either side accepts (file payload cap plus headroom).
pub const MAX_FRAME: usize = 8 * 1024 * 1024 + 64 * 1024;
pub const MAX_PAYLOAD: usize = 8 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Level {
    Info,
    Warning,
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Severity {
    Error,
    Warning,
    Information,
    Hint,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnostic {
    pub line: u32,
    pub column: u32,
    pub end_line: u32,
    pub end_column: u32,
    pub severity: Severity,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompletionItem {
    pub label: String,
    pub insert_text: Option<String>,
    pub detail: Option<String>,
}

/// Requests. The first group goes host -> extension, the second extension -> host.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Call {
    Activate,
    RunCommand { id: String },
    Complete { path: String, line: u32, column: u32 },
    Hover { path: String, line: u32, column: u32 },
    Shutdown,

    // Always allowed.
    RegisterCommand { id: String, title: String },
    SetStatusItem { id: String, text: String, tooltip: Option<String> },
    Notify { level: Level, message: String },
    // Capability `workspace-read` / `workspace-write` (workspace-relative paths).
    ReadFile { path: String },
    WriteFile { path: String, data: Vec<u8> },
    // Capability `settings-read`.
    GetSetting { key: String },
    // Capability `language-features`.
    PublishDiagnostics { path: String, diagnostics: Vec<Diagnostic> },
    // Capability `http`; performed by the IDE through safe_fetch.
    HttpGet { url: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reply {
    Ok,
    Bytes(Vec<u8>),
    Setting(Option<String>),
    Completions(Vec<CompletionItem>),
    Hover(Option<String>),
    Err(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Frame {
    Hello { version: u32 },
    Welcome { version: u32 },
    Reject { reason: String },
    Req { id: u64, call: Call },
    Res { id: u64, reply: Reply },
}

pub fn write_frame<W: Write>(w: &mut W, frame: &Frame) -> io::Result<()> {
    let body = postcard::to_stdvec(frame).map_err(io::Error::other)?;
    if body.len() > MAX_FRAME {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "frame too large"));
    }
    w.write_all(&(body.len() as u32).to_le_bytes())?;
    w.write_all(&body)?;
    w.flush()
}

pub fn read_frame<R: Read>(r: &mut R) -> io::Result<Frame> {
    let mut len = [0u8; 4];
    r.read_exact(&mut len)?;
    let len = u32::from_le_bytes(len) as usize;
    if len > MAX_FRAME {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "frame too large"));
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body)?;
    postcard::from_bytes(&body).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_round_trip() {
        let f = Frame::Req { id: 7, call: Call::WriteFile { path: "a".into(), data: vec![1, 2, 3] } };
        let mut buf = Vec::new();
        write_frame(&mut buf, &f).unwrap();
        assert_eq!(read_frame(&mut buf.as_slice()).unwrap(), f);
    }

    #[test]
    fn oversized_length_is_rejected_before_allocating() {
        let buf = u32::MAX.to_le_bytes();
        assert!(read_frame(&mut buf.as_slice()).is_err());
    }
}
