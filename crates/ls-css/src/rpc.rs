//! JSON-RPC over stdio with Content-Length framing (bounded).

use serde_json::{json, Value};
use std::io::{self, BufRead, Write};

const MAX_BODY: usize = 64 * 1024 * 1024;
const MAX_HEADER_LINE: u64 = 4096;

pub fn read_message<R: BufRead>(r: &mut R) -> io::Result<Option<Value>> {
    let mut len: Option<usize> = None;
    loop {
        let mut line = String::new();
        let n = io::Read::take(&mut *r, MAX_HEADER_LINE).read_line(&mut line)?;
        if n == 0 {
            return Ok(None);
        }
        let l = line.trim_end();
        if l.is_empty() {
            break;
        }
        if let Some(v) = l.to_ascii_lowercase().strip_prefix("content-length:") {
            len = v.trim().parse().ok();
        }
    }
    let len = len.ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "missing Content-Length"))?;
    if len > MAX_BODY {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "message too large"));
    }
    let mut buf = vec![0u8; len];
    r.read_exact(&mut buf)?;
    serde_json::from_slice(&buf).map(Some).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

pub fn write_message<W: Write>(w: &mut W, v: &Value) -> io::Result<()> {
    let body = serde_json::to_vec(v)?;
    write!(w, "Content-Length: {}\r\n\r\n", body.len())?;
    w.write_all(&body)?;
    w.flush()
}

pub enum Reply {
    /// Notification handled (or request with null result).
    None,
    Ok(Value),
    Err(i64, String),
}

pub trait Handler {
    /// `out` collects server-initiated messages (e.g. publishDiagnostics).
    fn handle(&mut self, method: &str, params: &Value, out: &mut Vec<Value>) -> Reply;
}

pub fn notification(method: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "method": method, "params": params})
}

/// Serve until `exit`. Returns the process exit code.
pub fn serve<H: Handler, R: BufRead, W: Write>(h: &mut H, r: &mut R, w: &mut W) -> i32 {
    let mut shutdown = false;
    loop {
        let msg = match read_message(r) {
            Ok(Some(m)) => m,
            Ok(None) => return i32::from(!shutdown),
            Err(_) => return 1,
        };
        let method = msg["method"].as_str().unwrap_or("").to_string();
        let id = msg.get("id").cloned().filter(|v| !v.is_null());
        if method == "exit" {
            return i32::from(!shutdown);
        }
        if method.is_empty() {
            continue; // response to a server request; none are sent
        }
        let mut out = Vec::new();
        let reply = if method == "shutdown" {
            shutdown = true;
            Reply::Ok(Value::Null)
        } else {
            h.handle(&method, &msg["params"], &mut out)
        };
        for m in &out {
            if write_message(w, m).is_err() {
                return 1;
            }
        }
        if let Some(id) = id {
            let body = match reply {
                Reply::Ok(v) => json!({"jsonrpc": "2.0", "id": id, "result": v}),
                Reply::None => json!({"jsonrpc": "2.0", "id": id, "result": Value::Null}),
                Reply::Err(c, m) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": c, "message": m}}),
            };
            if write_message(w, &body).is_err() {
                return 1;
            }
        }
    }
}
