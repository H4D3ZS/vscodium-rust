//! One debug session: lifecycle plus the typed request surface.
//!
//! Order: initialize -> launch/attach (sent, not awaited: debugpy and others
//! answer it only after configurationDone) -> wait `initialized` ->
//! setBreakpoints -> configurationDone -> launch response.

use crate::client::{Client, Pending};
use crate::error::{DapError, Result};
use crate::transport::Adapter;
use crate::types::*;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default)]
pub struct StartSpec {
    /// `launch` or `attach`.
    pub request: String,
    /// Adapter-specific body of the launch/attach request (already substituted).
    pub config: Value,
    /// Source path -> breakpoints, sent before `configurationDone`.
    pub breakpoints: Vec<(String, Vec<SourceBreakpoint>)>,
}

pub struct Session {
    client: Client,
    pub capabilities: Value,
    pub adapter_name: String,
    /// Events seen while starting, replayed first by `next_event`.
    stash: VecDeque<Event>,
    attach: bool,
}

impl Session {
    pub fn start(adapter: &dyn Adapter, spec: &StartSpec) -> Result<Self> {
        let client = Client::connect(adapter.connect()?);
        let init = json!({
            "clientID": "vscodium-rust", "clientName": "vscodium-rust", "adapterID": adapter.name(),
            "linesStartAt1": true, "columnsStartAt1": true, "pathFormat": "path",
            "supportsVariableType": true, "supportsRunInTerminalRequest": false,
        });
        let capabilities = client.request("initialize", init)?;
        let mut s = Self {
            client,
            capabilities,
            adapter_name: adapter.name(),
            stash: VecDeque::new(),
            attach: spec.request == "attach",
        };
        s.configure(spec)?;
        Ok(s)
    }

    fn configure(&mut self, spec: &StartSpec) -> Result<()> {
        let cmd = if self.attach { "attach" } else { "launch" };
        let mut launch = self.client.send(cmd, spec.config.clone())?;
        self.wait_initialized(&mut launch)?;
        for (path, bps) in &spec.breakpoints {
            self.set_breakpoints(path, bps)?;
        }
        let _ = self.client.request("setExceptionBreakpoints", json!({"filters": []}));
        if self.capabilities.get("supportsConfigurationDoneRequest").and_then(Value::as_bool) != Some(false) {
            self.client.request("configurationDone", json!({}))?;
        }
        match launch.poll() {
            Some(r) => r.map(|_| ()),
            None => launch.wait(self.client.timeout).map(|_| ()),
        }
    }

    fn wait_initialized(&mut self, launch: &mut Pending) -> Result<()> {
        let deadline = Instant::now() + self.client.timeout;
        while Instant::now() < deadline {
            if let Some(Err(e)) = launch.poll() {
                return Err(e);
            }
            match self.client.next_event(Duration::from_millis(50)) {
                Some(Event::Initialized) => return Ok(()),
                Some(Event::Closed) => return Err(DapError::Closed),
                Some(ev) => self.stash.push_back(ev),
                None => {}
            }
        }
        Err(DapError::Timeout("initialized event".into()))
    }

    /// Next event, waiting up to `timeout`.
    pub fn next_event(&mut self, timeout: Duration) -> Option<Event> {
        self.stash.pop_front().or_else(|| self.client.next_event(timeout))
    }

    pub fn try_event(&mut self) -> Option<Event> {
        self.stash.pop_front().or_else(|| self.client.try_event())
    }

    fn call<T: serde::de::DeserializeOwned>(&self, cmd: &str, args: Value, key: &str) -> Result<Vec<T>> {
        let body = self.client.request(cmd, args)?;
        Ok(serde_json::from_value(body.get(key).cloned().unwrap_or(Value::Array(vec![])))?)
    }

    /// Replace all breakpoints in `path`.
    pub fn set_breakpoints(&self, path: &str, bps: &[SourceBreakpoint]) -> Result<Vec<BreakpointInfo>> {
        let args = json!({"source": {"path": path}, "breakpoints": bps});
        self.call("setBreakpoints", args, "breakpoints")
    }

    pub fn threads(&self) -> Result<Vec<Thread>> {
        self.call("threads", json!({}), "threads")
    }

    pub fn stack_trace(&self, thread_id: i64) -> Result<Vec<StackFrame>> {
        self.call("stackTrace", json!({"threadId": thread_id, "startFrame": 0, "levels": 64}), "stackFrames")
    }

    pub fn scopes(&self, frame_id: i64) -> Result<Vec<Scope>> {
        self.call("scopes", json!({"frameId": frame_id}), "scopes")
    }

    /// Children of a scope or structured variable (call lazily on expand).
    pub fn variables(&self, reference: i64) -> Result<Vec<Variable>> {
        self.call("variables", json!({"variablesReference": reference}), "variables")
    }

    pub fn evaluate(&self, expr: &str, frame_id: Option<i64>, ctx: EvalContext) -> Result<EvalResult> {
        let mut args = json!({"expression": expr, "context": ctx.as_str()});
        if let Some(f) = frame_id {
            args["frameId"] = json!(f);
        }
        Ok(serde_json::from_value(self.client.request("evaluate", args)?)?)
    }

    fn thread_cmd(&self, cmd: &str, thread_id: i64) -> Result<()> {
        self.client.request(cmd, json!({"threadId": thread_id})).map(|_| ())
    }

    pub fn continue_(&self, thread_id: i64) -> Result<()> {
        self.thread_cmd("continue", thread_id)
    }
    pub fn next(&self, thread_id: i64) -> Result<()> {
        self.thread_cmd("next", thread_id)
    }
    pub fn step_in(&self, thread_id: i64) -> Result<()> {
        self.thread_cmd("stepIn", thread_id)
    }
    pub fn step_out(&self, thread_id: i64) -> Result<()> {
        self.thread_cmd("stepOut", thread_id)
    }
    pub fn pause(&self, thread_id: i64) -> Result<()> {
        self.thread_cmd("pause", thread_id)
    }

    /// End the session. Launched programs are terminated; attached ones are left running.
    pub fn disconnect(self) {
        let args = json!({"terminateDebuggee": !self.attach});
        if let Ok(p) = self.client.send("disconnect", args) {
            let _ = p.wait(Duration::from_secs(3));
        }
        self.client.kill();
    }
}
