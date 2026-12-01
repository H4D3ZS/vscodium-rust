//! Folding worker messages into `DebugState`.

use super::controller::{FrameInfo, Msg, VarInfo};
use super::state::{DebugSessionStatus, DebugState, DebugThread, DebugVariable, StackFrame};

/// What the caller should do after a message was applied.
#[derive(Debug, PartialEq, Eq)]
pub enum Effect {
    None,
    Toast(String),
    ToastError(String),
    /// Console line (text, is_err).
    Console(String, bool),
    /// Show this location in the editor.
    Reveal {
        file: String,
        line: usize,
    },
}

fn row(v: VarInfo, depth: usize) -> DebugVariable {
    DebugVariable {
        name: v.name,
        value: v.value,
        var_type: v.type_name,
        depth,
        reference: v.reference,
        expanded: false,
    }
}

impl DebugState {
    pub fn apply(&mut self, msg: Msg) -> Effect {
        match msg {
            Msg::Log(l) => {
                self.debug_output.push(format!("[DAP] {l}"));
                Effect::None
            }
            Msg::Started { adapter } => {
                self.adapter_attached = true;
                self.debug_output
                    .push(format!("[DAP] Connected to {adapter}."));
                Effect::None
            }
            Msg::Running => {
                self.session_status = DebugSessionStatus::Running;
                Effect::None
            }
            Msg::Stopped {
                reason,
                threads,
                thread_id,
                frames,
            } => self.on_stopped(reason, threads, thread_id, frames),
            Msg::Scopes { scopes, first } => {
                self.set_scopes(scopes, first);
                Effect::None
            }
            Msg::Children { reference, vars } => {
                self.insert_children(reference, vars);
                Effect::None
            }
            Msg::Watches(vals) => {
                for (w, v) in self.watch_expressions.iter_mut().zip(vals) {
                    w.value = v;
                }
                Effect::None
            }
            Msg::Console { text, is_err } => Effect::Console(text, is_err),
            Msg::Failed(e) => {
                self.stop_session();
                Effect::ToastError(e)
            }
            Msg::Ended => {
                self.stop_session();
                Effect::Toast("Debug session ended".into())
            }
        }
    }

    fn on_stopped(
        &mut self,
        reason: String,
        threads: Vec<(i64, String)>,
        tid: i64,
        frames: Vec<FrameInfo>,
    ) -> Effect {
        self.threads = threads
            .into_iter()
            .map(|(id, name)| DebugThread {
                id: id as usize,
                name,
                status: if id == tid {
                    format!("paused ({reason})")
                } else {
                    "paused".into()
                },
            })
            .collect();
        self.call_stack = frames
            .into_iter()
            .map(|f| StackFrame {
                id: f.id as usize,
                name: f.name,
                file: f.file,
                line: f.line,
            })
            .collect();
        self.selected_frame = 0;
        self.debug_output.push(format!("[DAP] Stopped: {reason}"));
        self.show_frame(0)
    }

    /// Mark frame `idx` as the current location.
    pub fn show_frame(&mut self, idx: usize) -> Effect {
        let Some(f) = self.call_stack.get(idx) else {
            self.session_status = DebugSessionStatus::Running;
            return Effect::None;
        };
        let (file, line) = (f.file.clone(), f.line);
        self.session_status = DebugSessionStatus::Paused {
            file: file.clone(),
            line,
        };
        if file.is_empty() {
            Effect::None
        } else {
            Effect::Reveal { file, line }
        }
    }

    fn set_scopes(&mut self, scopes: Vec<VarInfo>, first: Vec<VarInfo>) {
        self.variables.clear();
        for (i, s) in scopes.into_iter().enumerate() {
            let mut r = row(s, 0);
            if i == 0 {
                r.expanded = true;
            }
            self.variables.push(r);
            if i == 0 {
                self.variables
                    .extend(first.iter().cloned().map(|v| row(v, 1)));
            }
        }
    }

    fn insert_children(&mut self, reference: i64, vars: Vec<VarInfo>) {
        let Some(i) = self
            .variables
            .iter()
            .position(|v| v.reference == reference && v.expanded)
        else {
            return;
        };
        let depth = self.variables[i].depth;
        if self.variables.get(i + 1).is_some_and(|n| n.depth > depth) {
            return; // already populated
        }
        let kids: Vec<_> = vars.into_iter().map(|v| row(v, depth + 1)).collect();
        self.variables.splice(i + 1..i + 1, kids);
    }

    /// Expand/collapse variable row `idx`. Returns the reference to fetch, if any.
    pub fn toggle_variable(&mut self, idx: usize) -> Option<i64> {
        let v = self.variables.get_mut(idx)?;
        if v.reference == 0 {
            return None;
        }
        if v.expanded {
            v.expanded = false;
            let depth = v.depth;
            let end = self.variables[idx + 1..]
                .iter()
                .position(|n| n.depth <= depth)
                .map_or(self.variables.len(), |p| idx + 1 + p);
            self.variables.drain(idx + 1..end);
            None
        } else {
            v.expanded = true;
            Some(v.reference)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vi(name: &str, reference: i64) -> VarInfo {
        VarInfo {
            name: name.into(),
            value: "v".into(),
            type_name: String::new(),
            reference,
        }
    }

    #[test]
    fn variables_tree_expands_lazily_and_collapses() {
        let mut d = DebugState::default();
        d.apply(Msg::Scopes {
            scopes: vec![vi("Locals", 10), vi("Globals", 20)],
            first: vec![vi("x", 0), vi("p", 11)],
        });
        assert_eq!(
            d.variables
                .iter()
                .map(|v| (v.name.as_str(), v.depth))
                .collect::<Vec<_>>(),
            [("Locals", 0), ("x", 1), ("p", 1), ("Globals", 0)]
        );
        assert_eq!(d.toggle_variable(2), Some(11));
        d.apply(Msg::Children {
            reference: 11,
            vars: vec![vi("a", 0), vi("b", 0)],
        });
        assert_eq!(d.variables.len(), 6);
        assert_eq!(d.variables[3].depth, 2);
        assert_eq!(d.toggle_variable(2), None, "second click collapses");
        assert_eq!(d.variables.len(), 4);
        assert_eq!(
            d.toggle_variable(1),
            None,
            "leaf rows have nothing to fetch"
        );
    }

    #[test]
    fn stop_marks_location_and_ended_resets() {
        let mut d = DebugState::default();
        let frames = vec![FrameInfo {
            id: 5,
            name: "main".into(),
            file: "/w/a.rs".into(),
            line: 7,
        }];
        let eff = d.apply(Msg::Stopped {
            reason: "breakpoint".into(),
            threads: vec![(1, "main".into())],
            thread_id: 1,
            frames,
        });
        assert_eq!(
            eff,
            Effect::Reveal {
                file: "/w/a.rs".into(),
                line: 7
            }
        );
        assert_eq!(d.stopped_line_in("/w/a.rs"), Some(7));
        d.apply(Msg::Ended);
        assert!(!d.is_debugging() && d.call_stack.is_empty());
    }
}
