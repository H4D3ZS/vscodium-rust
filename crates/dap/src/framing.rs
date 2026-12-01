//! DAP wire framing: `Content-Length: N\r\n\r\n<json>`.

use crate::error::{DapError, Result};
use serde_json::Value;
use std::io::{BufRead, Read, Write};

/// A single DAP message is never legitimately larger than this.
pub const MAX_MESSAGE_BYTES: usize = 16 * 1024 * 1024;
const MAX_HEADER_LINES: usize = 32;

/// Read one message. `Ok(None)` is a clean EOF between messages.
pub fn read_message(r: &mut dyn BufRead) -> Result<Option<Value>> {
    let mut len: Option<usize> = None;
    for _ in 0..MAX_HEADER_LINES {
        let mut line = String::new();
        if r.take(8192).read_line(&mut line)? == 0 {
            return if len.is_none() { Ok(None) } else { Err(DapError::Protocol("EOF in header".into())) };
        }
        let line = line.trim_end_matches(['\r', '\n']);
        if line.is_empty() {
            let n = len.ok_or_else(|| DapError::Protocol("missing Content-Length".into()))?;
            return read_body(r, n).map(Some);
        }
        if let Some((k, v)) = line.split_once(':') {
            if k.eq_ignore_ascii_case("content-length") {
                len = Some(v.trim().parse().map_err(|_| DapError::Protocol("bad Content-Length".into()))?);
            }
        }
    }
    Err(DapError::Protocol("too many header lines".into()))
}

fn read_body(r: &mut dyn BufRead, n: usize) -> Result<Value> {
    if n > MAX_MESSAGE_BYTES {
        return Err(DapError::Protocol(format!("message of {n} bytes exceeds cap")));
    }
    let mut buf = vec![0u8; n];
    r.read_exact(&mut buf)?;
    Ok(serde_json::from_slice(&buf)?)
}

/// Write one framed message and flush.
pub fn write_message(w: &mut dyn Write, msg: &Value) -> Result<()> {
    let body = serde_json::to_vec(msg)?;
    write!(w, "Content-Length: {}\r\n\r\n", body.len())?;
    w.write_all(&body)?;
    w.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn round_trip_two_messages() {
        let mut buf = Vec::new();
        write_message(&mut buf, &json!({"seq":1})).unwrap();
        write_message(&mut buf, &json!({"seq":2,"s":"héllo"})).unwrap();
        let mut r = std::io::Cursor::new(buf);
        assert_eq!(read_message(&mut r).unwrap().unwrap()["seq"], 1);
        assert_eq!(read_message(&mut r).unwrap().unwrap()["s"], "héllo");
        assert!(read_message(&mut r).unwrap().is_none());
    }

    #[test]
    fn rejects_oversize_and_missing_length() {
        let big = format!("Content-Length: {}\r\n\r\n", MAX_MESSAGE_BYTES + 1);
        assert!(read_message(&mut std::io::Cursor::new(big.into_bytes())).is_err());
        assert!(read_message(&mut std::io::Cursor::new(b"X: 1\r\n\r\n{}".to_vec())).is_err());
    }
}
