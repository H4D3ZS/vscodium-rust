//! The session worker thread: owns the `dap::Session`, turns UI commands into
//! DAP requests and adapter events into UI messages.

use super::controller::{Cmd, FrameInfo, Inbox, Msg, VarInfo};
use super::launch::LaunchRequest;
use dap::adapters::AdapterKind;
use dap::subst::SubstContext;
use dap::{DapError, EvalContext, Event, Session, StartSpec};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::Arc;
use std::time::Duration;

/// Longest variable/result text forwarded to the UI.
const MAX_VALUE_BYTES: usize = 4 * 1024;

pub fn run(req: LaunchRequest, rx: Receiver<Cmd>, inbox: Arc<Inbox>) {
    match start(&req, &inbox) {
        Ok(session) => {
            inbox.push(Msg::Started {
                adapter: session.adapter_name.clone(),
            });
            Worker::new(session, rx, inbox).pump();
        }
        Err(e) => inbox.push(Msg::Failed(e.to_string())),
    }
}

fn start(req: &LaunchRequest, inbox: &Inbox) -> Result<Session, DapError> {
    let mut cfg = req.config.clone();
    let kind = AdapterKind::from_type(&cfg.kind).ok_or_else(|| {
        DapError::NotInstalled(format!("No debug adapter for launch type '{}'.", cfg.kind))
    })?;
    let resolved = kind.resolve(&req.workspace)?;
    if cfg.pre_launch_task.is_some() {
        inbox.push(Msg::Log(
            "preLaunchTask is not supported yet; run the task manually first.".into(),
        ));
    }
    if kind == AdapterKind::Lldb && cfg.program.is_none() && cfg.request == "launch" {
        inbox.push(Msg::Log("Building with cargo...".into()));
        let bin = dap::defaults::rust_binary(&req.workspace)?
            .to_string_lossy()
            .into_owned();
        cfg.raw["program"] = serde_json::json!(bin);
        cfg.program = Some(bin);
    }
    let ctx = SubstContext::new(&req.workspace, req.active_file.clone());
    let spec = StartSpec {
        request: cfg.request.clone(),
        config: dap::defaults::request_body(&cfg, resolved.flavor, &ctx),
        breakpoints: req.breakpoints.clone(),
    };
    Session::start(&*resolved.adapter, &spec)
}

struct Worker {
    session: Session,
    rx: Receiver<Cmd>,
    inbox: Arc<Inbox>,
    thread: i64,
    frames: Vec<FrameInfo>,
    selected: usize,
    watches: Vec<String>,
    paused: bool,
}

fn clipped(s: &str) -> String {
    core_kit::clip(s, MAX_VALUE_BYTES).to_string()
}

fn var_info(v: dap::Variable) -> VarInfo {
    VarInfo {
        value: clipped(&v.value),
        type_name: v.type_name.unwrap_or_default(),
        reference: v.variables_reference,
        name: v.name,
    }
}

impl Worker {
    fn new(session: Session, rx: Receiver<Cmd>, inbox: Arc<Inbox>) -> Self {
        Self {
            session,
            rx,
            inbox,
            thread: 0,
            frames: vec![],
            selected: 0,
            watches: vec![],
            paused: false,
        }
    }

    fn pump(mut self) {
        loop {
            loop {
                match self.rx.try_recv() {
                    Ok(cmd) => {
                        if self.handle(cmd) {
                            return self.finish();
                        }
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return self.finish(),
                }
            }
            if let Some(ev) = self.session.next_event(Duration::from_millis(20)) {
                if self.on_event(ev) {
                    return self.finish();
                }
            }
        }
    }

    fn finish(self) {
        self.session.disconnect();
        self.inbox.push(Msg::Ended);
    }

    fn log(&self, what: &str, e: DapError) {
        self.inbox.push(Msg::Log(format!("{what} failed: {e}")));
    }

    fn resume(&mut self, what: &str, f: impl Fn(&Session, i64) -> dap::Result<()>) {
        match f(&self.session, self.thread) {
            Ok(()) => {
                self.paused = false;
                self.inbox.push(Msg::Running);
            }
            Err(e) => self.log(what, e),
        }
    }

    /// Returns true when the session should end.
    fn handle(&mut self, cmd: Cmd) -> bool {
        match cmd {
            Cmd::Stop => return true,
            Cmd::Continue => self.resume("continue", Session::continue_),
            Cmd::Next => self.resume("step over", Session::next),
            Cmd::StepIn => self.resume("step in", Session::step_in),
            Cmd::StepOut => self.resume("step out", Session::step_out),
            Cmd::Pause => {
                if let Err(e) = self.session.pause(self.thread) {
                    self.log("pause", e);
                }
            }
            Cmd::SelectFrame(i) => {
                self.selected = i.min(self.frames.len().saturating_sub(1));
                self.send_scopes();
            }
            Cmd::Expand(r) => match self.session.variables(r) {
                Ok(v) => self.inbox.push(Msg::Children {
                    reference: r,
                    vars: v.into_iter().map(var_info).collect(),
                }),
                Err(e) => self.log("variables", e),
            },
            Cmd::Repl(expr) => self.repl(&expr),
            Cmd::SetWatches(w) => {
                self.watches = w;
                self.eval_watches();
            }
            Cmd::SetBreakpoints(file, bps) => {
                if let Err(e) = self.session.set_breakpoints(&file, &bps) {
                    self.log("setBreakpoints", e);
                }
            }
        }
        false
    }

    fn on_event(&mut self, ev: Event) -> bool {
        match ev {
            Event::Stopped {
                reason, thread_id, ..
            } => self.on_stopped(reason, thread_id),
            Event::Continued { .. } => self.inbox.push(Msg::Running),
            Event::Output { category, text } if category != "telemetry" => {
                let text = text.trim_end_matches('\n').to_string();
                self.inbox.push(Msg::Console {
                    text,
                    is_err: category == "stderr",
                });
            }
            Event::Exited { code } => self
                .inbox
                .push(Msg::Log(format!("Process exited with code {code}."))),
            Event::Terminated | Event::Closed => return true,
            _ => {}
        }
        false
    }

    fn on_stopped(&mut self, reason: String, thread_id: Option<i64>) {
        let threads = self.session.threads().unwrap_or_default();
        self.thread = thread_id
            .or_else(|| threads.first().map(|t| t.id))
            .unwrap_or(0);
        self.frames = self
            .session
            .stack_trace(self.thread)
            .unwrap_or_default()
            .into_iter()
            .map(|f| FrameInfo {
                id: f.id,
                file: f.source.and_then(|s| s.path).unwrap_or_default(),
                line: f.line as usize,
                name: f.name,
            })
            .collect();
        self.selected = 0;
        self.paused = true;
        let threads = threads.into_iter().map(|t| (t.id, t.name)).collect();
        self.inbox.push(Msg::Stopped {
            reason,
            threads,
            thread_id: self.thread,
            frames: self.frames.clone(),
        });
        self.send_scopes();
    }

    fn frame_id(&self) -> Option<i64> {
        self.frames.get(self.selected).map(|f| f.id)
    }

    fn send_scopes(&mut self) {
        let Some(frame) = self.frame_id() else { return };
        let scopes = self.session.scopes(frame).unwrap_or_default();
        let first_ref = scopes
            .iter()
            .find(|s| !s.expensive)
            .map(|s| s.variables_reference);
        let first = first_ref
            .and_then(|r| self.session.variables(r).ok())
            .unwrap_or_default();
        let scopes = scopes
            .into_iter()
            .map(|s| VarInfo {
                name: s.name,
                value: String::new(),
                type_name: String::new(),
                reference: s.variables_reference,
            })
            .collect();
        self.inbox.push(Msg::Scopes {
            scopes,
            first: first.into_iter().map(var_info).collect(),
        });
        self.eval_watches();
    }

    fn eval_watches(&self) {
        if !self.paused || self.watches.is_empty() {
            return;
        }
        let vals = self.watches.iter().map(|w| {
            match self
                .session
                .evaluate(w, self.frame_id(), EvalContext::Watch)
            {
                Ok(r) => clipped(&r.result),
                Err(e) => format!("<{e}>"),
            }
        });
        self.inbox.push(Msg::Watches(vals.collect()));
    }

    fn repl(&self, expr: &str) {
        let msg = match self
            .session
            .evaluate(expr, self.frame_id(), EvalContext::Repl)
        {
            Ok(r) => Msg::Console {
                text: clipped(&r.result),
                is_err: false,
            },
            Err(e) => Msg::Console {
                text: e.to_string(),
                is_err: true,
            },
        };
        self.inbox.push(msg);
    }
}
