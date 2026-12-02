use anyhow::{anyhow, Context, Result};
use serde_json::Value;
use std::collections::HashMap;
use std::io::{self, BufRead, Read};
use std::sync::{mpsc, Mutex};
use std::time::Duration;

const MAX_HEADER_BYTES: u64 = 8 * 1024;
const MAX_CONTENT_BYTES: usize = 64 * 1024 * 1024;
const MAX_PENDING_REQUESTS: usize = 128;

pub(super) fn read_frame(reader: &mut impl BufRead) -> io::Result<Option<Vec<u8>>> {
    let mut headers = reader.take(MAX_HEADER_BYTES);
    let mut line = String::new();
    let mut content_length = None;
    loop {
        line.clear();
        if headers.read_line(&mut line)? == 0 {
            if headers.limit() == MAX_HEADER_BYTES {
                return Ok(None);
            }
            return Err(invalid_frame("incomplete LSP headers"));
        }
        if !line.ends_with('\n') {
            return Err(invalid_frame("unterminated LSP header"));
        }
        let header = line.trim();
        if header.is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':') {
            if name.eq_ignore_ascii_case("Content-Length") {
                let length = value
                    .trim()
                    .parse::<usize>()
                    .map_err(|_| invalid_frame("invalid LSP content length"))?;
                if length > MAX_CONTENT_BYTES || content_length.replace(length).is_some() {
                    return Err(invalid_frame("oversized or duplicate LSP content length"));
                }
            }
        }
    }

    let length = content_length.ok_or_else(|| invalid_frame("missing LSP content length"))?;
    let mut content = vec![0; length];
    reader.read_exact(&mut content)?;
    Ok(Some(content))
}

fn invalid_frame(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[derive(Default)]
pub(super) struct PendingRequests(Mutex<RequestState>);

#[derive(Default)]
struct RequestState {
    closed: bool,
    replies: HashMap<i64, mpsc::SyncSender<Value>>,
}

impl PendingRequests {
    pub(super) fn request(
        &self,
        id: i64,
        method: &str,
        timeout: Duration,
        write: impl FnOnce() -> Result<()>,
    ) -> Result<Value> {
        let (send, receive) = mpsc::sync_channel(1);
        {
            let mut state = self
                .0
                .lock()
                .map_err(|_| anyhow!("LSP request lock poisoned"))?;
            if state.closed {
                return Err(anyhow!("LSP server connection closed"));
            }
            if state.replies.len() >= MAX_PENDING_REQUESTS {
                return Err(anyhow!("too many pending LSP requests"));
            }
            state.replies.insert(id, send);
        }
        let result = write().and_then(|()| {
            receive
                .recv_timeout(timeout)
                .with_context(|| format!("LSP request '{method}' (id {id}) failed"))
        });
        if result.is_err() {
            if let Ok(mut state) = self.0.lock() {
                state.replies.remove(&id);
            }
        }
        result
    }

    pub(super) fn resolve(&self, id: i64, response: Value) {
        let sender = self
            .0
            .lock()
            .ok()
            .and_then(|mut state| state.replies.remove(&id));
        if let Some(sender) = sender {
            let _ = sender.try_send(response);
        }
    }

    pub(super) fn close(&self) {
        if let Ok(mut state) = self.0.lock() {
            state.closed = true;
            state.replies.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_consecutive_frames_and_clean_end_of_stream() {
        let mut wire = b"Content-Length: 2\r\n\r\n{}content-length: 4\r\n\r\nnull".as_slice();
        assert_eq!(
            read_frame(&mut wire).unwrap().as_deref(),
            Some(b"{}".as_slice())
        );
        assert_eq!(
            read_frame(&mut wire).unwrap().as_deref(),
            Some(b"null".as_slice())
        );
        assert!(read_frame(&mut wire).unwrap().is_none());
    }

    #[test]
    fn rejects_oversized_headers_and_bodies() {
        let header = "x".repeat(MAX_HEADER_BYTES as usize);
        let length = format!("Content-Length: {}\r\n\r\n", MAX_CONTENT_BYTES + 1);
        for wire in [header, length] {
            let error = read_frame(&mut wire.as_bytes()).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        }
    }

    #[test]
    fn timed_out_and_failed_writes_remove_pending_requests() {
        let pending = PendingRequests::default();
        let no_response = pending.request(1, "test", Duration::ZERO, || Ok(()));
        assert!(no_response.is_err());
        assert!(pending.0.lock().unwrap().replies.is_empty());
        pending.resolve(1, json!({ "result": "late" }));

        let write_error =
            pending.request(2, "test", Duration::ZERO, || Err(anyhow!("broken pipe")));
        assert!(write_error.is_err());
        assert!(pending.0.lock().unwrap().replies.is_empty());
    }

    #[test]
    fn a_reply_completes_its_request_and_releases_the_slot() {
        let pending = PendingRequests::default();
        let result = pending.request(7, "test", Duration::ZERO, || {
            pending.resolve(7, json!({ "result": [] }));
            Ok(())
        });
        assert_eq!(result.unwrap(), json!({ "result": [] }));
        assert!(pending.0.lock().unwrap().replies.is_empty());
    }

    #[test]
    fn rejects_a_request_when_all_slots_are_in_use() {
        let pending = PendingRequests::default();
        {
            let mut state = pending.0.lock().unwrap();
            for id in 0..MAX_PENDING_REQUESTS as i64 {
                state.replies.insert(id, mpsc::sync_channel(1).0);
            }
        }
        let result = pending.request(MAX_PENDING_REQUESTS as i64, "test", Duration::ZERO, || {
            panic!("wrote a request without a free slot");
        });
        assert!(result.is_err());
    }

    #[test]
    fn reader_shutdown_releases_waiters_and_rejects_more_writes() {
        let pending = PendingRequests::default();
        let result = pending.request(1, "test", Duration::ZERO, || {
            pending.close();
            Ok(())
        });
        assert!(result.is_err());
        let result = pending.request(2, "test", Duration::ZERO, || {
            panic!("wrote to closed server")
        });
        assert!(result.is_err());
    }
}
