//! Debug actions on the app state: run, controls, tick polling, console eval.

use super::apply::Effect;
use super::controller::{Cmd, DebugController};
use super::launch::{self, Prepared};
use super::state::CtrlSlot;
use crate::app_state::HadesNativeState;
use std::path::PathBuf;
use std::sync::Arc;

impl HadesNativeState {
    /// Run button / F5 when idle. Never called on open: only from a click or key.
    pub fn debug_run(&mut self) {
        if !self.workspace.is_open {
            self.toast_manager.push_warning("Open a folder to debug.");
            return;
        }
        let root = self.workspace.root.clone();
        self.debug.bind_workspace(&root);
        let selected = self
            .run_configs
            .selected_launch_config()
            .map(|c| c.name.clone());
        let active: Option<PathBuf> = self.active_tab().map(|t| PathBuf::from(&t.path));
        let prepared = launch::prepare(
            &self.debug,
            &root,
            self.workspace.trusted,
            selected.as_deref(),
            active.as_deref(),
            &launch::approvals(),
        );
        match prepared {
            Prepared::Refused(why) => self.toast_manager.push_warning(&why),
            Prepared::NeedsApproval { name, summary } => {
                self.toast_manager.push_warning(&format!(
                    "launch.json '{name}' will run: {summary}. Click Run again to approve."
                ));
                self.debug.pending_approval = Some(name);
            }
            Prepared::Go(req) => self.debug_launch(*req),
        }
    }

    fn debug_launch(&mut self, req: launch::LaunchRequest) {
        self.debug.pending_approval = None;
        self.debug.reset_session();
        self.debug.session_name = Some(req.config.name.clone());
        self.debug.session_status = super::state::DebugSessionStatus::Running;
        self.debug
            .debug_output
            .push(format!("[DAP] Starting '{}'...", req.config.name));
        let names: Vec<String> = self
            .debug
            .watch_expressions
            .iter()
            .map(|w| w.expression.clone())
            .collect();
        let ctrl = DebugController::spawn(req.clone());
        ctrl.send(Cmd::SetWatches(names));
        self.debug.ctrl = CtrlSlot(Some(Arc::new(ctrl)));
        self.debug.last_request = Some(req);
    }

    pub fn debug_restart(&mut self) {
        let Some(req) = self.debug.last_request.clone() else {
            return self.debug_run();
        };
        self.debug.stop_session();
        self.debug_launch(req);
    }

    /// F5 / Continue button.
    pub fn debug_continue_or_run(&mut self) {
        if self.debug.is_debugging() {
            self.debug.send(Cmd::Continue);
        } else {
            self.debug_run();
        }
    }

    /// Drain worker messages. Called every app tick; true when the UI should redraw.
    pub fn poll_debug(&mut self) -> bool {
        if self.workspace.is_open {
            let root = self.workspace.root.clone();
            self.debug.bind_workspace(&root);
        }
        let Some(ctrl) = self.debug.ctrl.0.clone() else {
            return false;
        };
        let msgs = ctrl.drain();
        let changed = !msgs.is_empty();
        for m in msgs {
            let effect = self.debug.apply(m);
            self.run_effect(effect);
        }
        changed
    }

    fn run_effect(&mut self, effect: Effect) {
        match effect {
            Effect::None => {}
            Effect::Toast(t) => self.toast_manager.push_info(&t),
            Effect::ToastError(t) => self.toast_manager.push_error(&t),
            Effect::Console(text, is_err) if is_err => self.debug_console.log_err(text),
            Effect::Console(text, _) => self.debug_console.log(text),
            Effect::Reveal { file, line } => self.reveal_location(&file, line),
        }
    }

    fn reveal_location(&mut self, file: &str, line: usize) {
        self.open_file(file);
        let row = line.saturating_sub(1);
        if let Some(tab) = self.active_tab_mut() {
            tab.cursor_row = row;
            tab.scroll_to(row.saturating_sub(8));
            tab.model.set_cursor(row, 0);
        }
    }

    /// Click on a call-stack row.
    pub fn debug_select_frame(&mut self, idx: usize) {
        self.debug.selected_frame = idx;
        let effect = self.debug.show_frame(idx);
        self.debug.send(Cmd::SelectFrame(idx));
        self.run_effect(effect);
    }

    /// Click on a variables row.
    pub fn debug_toggle_variable(&mut self, idx: usize) {
        if let Some(reference) = self.debug.toggle_variable(idx) {
            self.debug.send(Cmd::Expand(reference));
        }
    }

    /// Enter in the debug console input.
    pub fn debug_console_submit(&mut self) {
        let expr = std::mem::take(&mut self.debug_console.input);
        if expr.trim().is_empty() {
            return;
        }
        if self.debug.adapter_attached {
            self.debug_console.echo(&expr);
            self.debug.send(Cmd::Repl(expr));
        } else {
            let status = self.debug.session_status.clone();
            self.debug_console.evaluate(&expr, &status);
        }
    }
}
