//! Debug state shown by the Run & Debug panel and the editor gutter.

use super::controller::{Cmd, DebugController};
use core_kit::CappedLines;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;

/// Caps on the retained debug output log.
const MAX_OUTPUT_LINES: usize = 2000;
const MAX_OUTPUT_BYTES: usize = 1024 * 1024;
const MAX_OUTPUT_LINE_BYTES: usize = 4 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Breakpoint {
    #[serde(skip)]
    pub id: usize,
    pub file: String,
    pub line: usize, // 1-indexed
    pub enabled: bool,
    pub condition: Option<String>,
    #[serde(default)]
    pub hit_condition: Option<String>,
    /// Logpoint message: logged instead of stopping.
    #[serde(default)]
    pub log_message: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DebugSessionStatus {
    Stopped,
    Running,
    Paused { file: String, line: usize },
}

#[derive(Clone, Debug)]
pub struct StackFrame {
    pub id: usize,
    pub name: String,
    pub file: String,
    pub line: usize,
}

/// One row of the flattened variables tree.
#[derive(Clone, Debug)]
pub struct DebugVariable {
    pub name: String,
    pub value: String,
    pub var_type: String,
    pub depth: usize,
    /// DAP variablesReference; non-zero rows can be expanded lazily.
    pub reference: i64,
    pub expanded: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DebugThread {
    pub id: usize,
    pub name: String,
    pub status: String,
}

#[derive(Clone, Debug)]
pub struct WatchExpression {
    pub expression: String,
    pub value: String,
}

/// Shared handle to the live session worker; `Debug`/`Clone` so `DebugState` keeps both.
#[derive(Clone, Default)]
pub struct CtrlSlot(pub Option<Arc<DebugController>>);

impl std::fmt::Debug for CtrlSlot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "CtrlSlot({})",
            if self.0.is_some() { "live" } else { "none" }
        )
    }
}

#[derive(Clone, Debug)]
pub struct DebugState {
    pub session_status: DebugSessionStatus,
    pub session_name: Option<String>,
    /// True while a DAP adapter is connected and past launch.
    pub adapter_attached: bool,
    pub breakpoints: Vec<Breakpoint>,
    pub call_stack: Vec<StackFrame>,
    pub variables: Vec<DebugVariable>,
    pub threads: Vec<DebugThread>,
    pub watch_expressions: Vec<WatchExpression>,
    pub debug_output: CappedLines,
    pub new_watch_input: String,
    pub is_adding_watch: bool,
    pub next_bp_id: usize,
    pub ctrl: CtrlSlot,
    pub selected_frame: usize,
    /// Breakpoint whose condition is being edited, and the edit buffer.
    pub cond_edit: Option<usize>,
    pub cond_input: String,
    /// launch.json entry waiting for the user's second click to approve it.
    pub pending_approval: Option<String>,
    /// What the last Run launched, for Restart.
    pub last_request: Option<super::launch::LaunchRequest>,
    pub(super) workspace: Option<PathBuf>,
}

impl Default for DebugState {
    fn default() -> Self {
        Self {
            session_status: DebugSessionStatus::Stopped,
            session_name: None,
            adapter_attached: false,
            breakpoints: Vec::new(),
            call_stack: Vec::new(),
            variables: Vec::new(),
            threads: Vec::new(),
            watch_expressions: Vec::new(),
            debug_output: CappedLines::new(
                MAX_OUTPUT_LINES,
                MAX_OUTPUT_BYTES,
                MAX_OUTPUT_LINE_BYTES,
            ),
            new_watch_input: String::new(),
            is_adding_watch: false,
            next_bp_id: 1,
            ctrl: CtrlSlot::default(),
            selected_frame: 0,
            cond_edit: None,
            cond_input: String::new(),
            pending_approval: None,
            last_request: None,
            workspace: None,
        }
    }
}

fn same_file(a: &str, b: &str) -> bool {
    a == b || a.replace('\\', "/") == b.replace('\\', "/")
}

impl DebugState {
    pub fn is_debugging(&self) -> bool {
        !matches!(self.session_status, DebugSessionStatus::Stopped)
    }

    pub fn is_paused(&self) -> bool {
        matches!(self.session_status, DebugSessionStatus::Paused { .. })
    }

    /// Send a command to the live session; false when there is none.
    pub fn send(&self, cmd: Cmd) -> bool {
        self.ctrl.0.as_ref().map(|c| c.send(cmd)).is_some()
    }

    /// Clear everything tied to a live session.
    pub fn reset_session(&mut self) {
        self.ctrl = CtrlSlot::default();
        self.session_status = DebugSessionStatus::Stopped;
        self.adapter_attached = false;
        self.call_stack.clear();
        self.variables.clear();
        self.threads.clear();
        self.selected_frame = 0;
        for w in &mut self.watch_expressions {
            w.value = String::new();
        }
    }

    pub fn stop_session(&mut self) {
        if let Some(name) = self.session_name.take() {
            self.debug_output
                .push(format!("[DAP] Debug session '{name}' stopped."));
        }
        self.reset_session();
    }

    /// Breakpoints enabled in `file`, as (line, kind-less data) for the gutter, sorted.
    pub fn lines_in(&self, file: &str) -> Vec<usize> {
        let mut v: Vec<usize> = self
            .breakpoints
            .iter()
            .filter(|b| b.enabled && same_file(&b.file, file))
            .map(|b| b.line)
            .collect();
        v.sort_unstable();
        v
    }

    pub fn has_breakpoint_at(&self, file: &str, line: usize) -> bool {
        self.breakpoints
            .iter()
            .any(|b| b.enabled && b.line == line && same_file(&b.file, file))
    }

    pub fn breakpoint_id_at(&self, file: &str, line: usize) -> Option<usize> {
        self.breakpoints
            .iter()
            .find(|b| b.line == line && same_file(&b.file, file))
            .map(|b| b.id)
    }

    /// The 1-based line the debuggee is paused at in `file`, if any.
    pub fn stopped_line_in(&self, file: &str) -> Option<usize> {
        match &self.session_status {
            DebugSessionStatus::Paused { file: f, line } if same_file(f, file) => Some(*line),
            _ => None,
        }
    }

    pub fn toggle_breakpoint(&mut self, file: &str, line: usize) -> bool {
        let pos = self
            .breakpoints
            .iter()
            .position(|b| b.line == line && same_file(&b.file, file));
        let added = pos.is_none();
        match pos {
            Some(p) => {
                self.breakpoints.remove(p);
            }
            None => {
                let id = self.next_bp_id;
                self.next_bp_id += 1;
                self.breakpoints.push(Breakpoint {
                    id,
                    file: file.to_string(),
                    line,
                    enabled: true,
                    condition: None,
                    hit_condition: None,
                    log_message: None,
                });
            }
        }
        self.breakpoints_changed(file);
        added
    }

    pub fn toggle_breakpoint_enabled(&mut self, id: usize) {
        if let Some(bp) = self.breakpoints.iter_mut().find(|b| b.id == id) {
            bp.enabled = !bp.enabled;
            let file = bp.file.clone();
            self.breakpoints_changed(&file);
        }
    }

    pub fn remove_breakpoint(&mut self, id: usize) {
        if let Some(file) = self
            .breakpoints
            .iter()
            .find(|b| b.id == id)
            .map(|b| b.file.clone())
        {
            self.breakpoints.retain(|b| b.id != id);
            self.breakpoints_changed(&file);
        }
    }

    /// Persist, and push the file's breakpoints to a live session.
    pub(super) fn breakpoints_changed(&mut self, file: &str) {
        self.persist();
        if self.ctrl.0.is_some() {
            self.send(Cmd::SetBreakpoints(
                file.to_string(),
                self.dap_breakpoints(file),
            ));
        }
    }

    pub fn dap_breakpoints(&self, file: &str) -> Vec<dap::SourceBreakpoint> {
        self.breakpoints
            .iter()
            .filter(|b| b.enabled && same_file(&b.file, file))
            .map(|b| dap::SourceBreakpoint {
                line: b.line as u32,
                condition: b.condition.clone(),
                hit_condition: b.hit_condition.clone(),
                log_message: b.log_message.clone(),
            })
            .collect()
    }

    pub fn add_watch(&mut self, expr: &str) {
        let trimmed = expr.trim();
        if trimmed.is_empty() {
            return;
        }
        self.watch_expressions.push(WatchExpression {
            expression: trimmed.to_string(),
            value: String::new(),
        });
        self.new_watch_input.clear();
        self.sync_watches();
    }

    pub fn remove_watch(&mut self, idx: usize) {
        if idx < self.watch_expressions.len() {
            self.watch_expressions.remove(idx);
            self.sync_watches();
        }
    }

    fn sync_watches(&self) {
        let exprs = self
            .watch_expressions
            .iter()
            .map(|w| w.expression.clone())
            .collect();
        self.send(Cmd::SetWatches(exprs));
    }
}
