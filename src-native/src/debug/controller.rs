//! Handle to one debug session running on its own worker thread.
//!
//! The UI never blocks on the adapter: it sends [`Cmd`]s and drains [`Msg`]s on
//! the app tick.

use super::launch::LaunchRequest;
use std::collections::VecDeque;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};

/// Messages kept for the UI between ticks; oldest are dropped past this.
const MAX_INBOX: usize = 4096;

pub enum Cmd {
    Continue,
    Next,
    StepIn,
    StepOut,
    Pause,
    Stop,
    SelectFrame(usize),
    /// Fetch children of a structured variable.
    Expand(i64),
    /// Evaluate in the selected frame for the debug console.
    Repl(String),
    SetWatches(Vec<String>),
    SetBreakpoints(String, Vec<dap::SourceBreakpoint>),
}

#[derive(Clone, Debug)]
pub struct FrameInfo {
    pub id: i64,
    pub name: String,
    pub file: String,
    pub line: usize,
}

#[derive(Clone, Debug)]
pub struct VarInfo {
    pub name: String,
    pub value: String,
    pub type_name: String,
    pub reference: i64,
}

pub enum Msg {
    Log(String),
    Started {
        adapter: String,
    },
    Running,
    Stopped {
        reason: String,
        threads: Vec<(i64, String)>,
        thread_id: i64,
        frames: Vec<FrameInfo>,
    },
    /// Top-level scopes of the selected frame, first scope already expanded.
    Scopes {
        scopes: Vec<VarInfo>,
        first: Vec<VarInfo>,
    },
    Children {
        reference: i64,
        vars: Vec<VarInfo>,
    },
    Watches(Vec<String>),
    Console {
        text: String,
        is_err: bool,
    },
    Failed(String),
    Ended,
}

#[derive(Default)]
pub struct Inbox(Mutex<VecDeque<Msg>>);

impl Inbox {
    pub fn push(&self, m: Msg) {
        let mut q = self.0.lock().unwrap();
        if q.len() >= MAX_INBOX {
            // Console/log chatter is expendable; state transitions are not.
            match q
                .iter()
                .position(|x| matches!(x, Msg::Console { .. } | Msg::Log(_)))
            {
                Some(i) => {
                    q.remove(i);
                }
                None => {
                    q.pop_front();
                }
            }
        }
        q.push_back(m);
    }
}

pub struct DebugController {
    tx: Sender<Cmd>,
    inbox: Arc<Inbox>,
}

impl DebugController {
    pub fn spawn(req: LaunchRequest) -> Self {
        let (tx, rx) = channel();
        let inbox = Arc::new(Inbox::default());
        let ib = inbox.clone();
        std::thread::spawn(move || super::worker::run(req, rx, ib));
        Self { tx, inbox }
    }

    pub fn send(&self, cmd: Cmd) {
        let _ = self.tx.send(cmd);
    }

    pub fn drain(&self) -> Vec<Msg> {
        self.inbox.0.lock().unwrap().drain(..).collect()
    }
}

impl Drop for DebugController {
    fn drop(&mut self) {
        let _ = self.tx.send(Cmd::Stop);
    }
}
