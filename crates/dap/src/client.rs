//! Request/response correlation and an event queue over one DAP connection.

use crate::error::{DapError, Result};
use crate::events::EventQueue;
use crate::framing::{read_message, write_message};
use crate::transport::Transport;
use crate::types::Event;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::Write;
use std::process::Child;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

type Waiters = Arc<Mutex<HashMap<i64, Sender<Result<Value>>>>>;
type SharedWriter = Arc<Mutex<Box<dyn Write + Send>>>;

/// A request in flight. Some adapters only answer `launch` after
/// `configurationDone`, so the caller must be able to send first and wait later.
pub struct Pending {
    rx: Receiver<Result<Value>>,
    command: String,
}

impl Pending {
    /// Non-blocking check; `None` while the response has not arrived.
    pub fn poll(&mut self) -> Option<Result<Value>> {
        self.rx.try_recv().ok()
    }

    pub fn wait(self, timeout: Duration) -> Result<Value> {
        match self.rx.recv_timeout(timeout) {
            Ok(r) => r,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Err(DapError::Timeout(self.command)),
            Err(_) => Err(DapError::Closed),
        }
    }
}

pub struct Client {
    writer: SharedWriter,
    seq: AtomicI64,
    waiters: Waiters,
    events: Arc<EventQueue>,
    child: Mutex<Option<Child>>,
    pub timeout: Duration,
}

impl Client {
    /// Take over a connected transport and start the reader thread.
    pub fn connect(t: Transport) -> Self {
        let writer: SharedWriter = Arc::new(Mutex::new(t.writer));
        let waiters: Waiters = Arc::default();
        let events = Arc::new(EventQueue::default());
        let (w2, e2, wr2) = (waiters.clone(), events.clone(), writer.clone());
        let mut reader = t.reader;
        std::thread::spawn(move || {
            while let Ok(Some(msg)) = read_message(&mut *reader) {
                dispatch(&msg, &w2, &e2, &wr2);
            }
            for (_, tx) in w2.lock().unwrap().drain() {
                let _ = tx.send(Err(DapError::Closed));
            }
            e2.push(Event::Closed);
        });
        Self {
            writer,
            seq: AtomicI64::new(1),
            waiters,
            events,
            child: Mutex::new(t.child),
            timeout: Duration::from_secs(30),
        }
    }

    pub fn send(&self, command: &str, arguments: Value) -> Result<Pending> {
        let seq = self.seq.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = channel();
        self.waiters.lock().unwrap().insert(seq, tx);
        let msg = json!({"seq": seq, "type": "request", "command": command, "arguments": arguments});
        let sent = write_message(&mut **self.writer.lock().unwrap(), &msg);
        if let Err(e) = sent {
            self.waiters.lock().unwrap().remove(&seq);
            return Err(e);
        }
        Ok(Pending { rx, command: command.to_string() })
    }

    /// Send and wait for the response body.
    pub fn request(&self, command: &str, arguments: Value) -> Result<Value> {
        self.send(command, arguments)?.wait(self.timeout)
    }

    /// Next event, waiting up to `timeout`.
    pub fn next_event(&self, timeout: Duration) -> Option<Event> {
        self.events.pop_wait(timeout)
    }

    pub fn try_event(&self) -> Option<Event> {
        self.events.pop()
    }

    /// Kill the adapter process, if we spawned one.
    pub fn kill(&self) {
        if let Some(mut c) = self.child.lock().unwrap().take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.kill();
    }
}

fn dispatch(msg: &Value, waiters: &Waiters, events: &EventQueue, writer: &SharedWriter) {
    match msg.get("type").and_then(Value::as_str) {
        Some("response") => {
            let Some(seq) = msg.get("request_seq").and_then(Value::as_i64) else { return };
            let Some(tx) = waiters.lock().unwrap().remove(&seq) else { return };
            let ok = msg.get("success").and_then(Value::as_bool).unwrap_or(false);
            let _ = tx.send(if ok {
                Ok(msg.get("body").cloned().unwrap_or(Value::Null))
            } else {
                let m = msg.get("message").and_then(Value::as_str).unwrap_or("request failed");
                Err(DapError::Adapter(m.to_string()))
            });
        }
        Some("event") => {
            let name = msg.get("event").and_then(Value::as_str).unwrap_or("");
            events.push(Event::parse(name, msg.get("body").unwrap_or(&Value::Null)));
        }
        Some("request") => reject_reverse_request(msg, writer),
        _ => {}
    }
}

/// Reverse requests (`runInTerminal`, `startDebugging`) are not supported yet:
/// adapters fall back to their internal console when told so.
fn reject_reverse_request(msg: &Value, writer: &SharedWriter) {
    let cmd = msg.get("command").and_then(Value::as_str).unwrap_or("");
    let reply = json!({
        "seq": 0, "type": "response",
        "request_seq": msg.get("seq").cloned().unwrap_or(Value::Null),
        "success": false, "command": cmd,
        "message": format!("{cmd} is not supported by this client"),
    });
    let _ = write_message(&mut **writer.lock().unwrap(), &reply);
}
