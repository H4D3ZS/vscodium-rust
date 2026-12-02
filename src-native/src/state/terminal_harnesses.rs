use super::*;
use ::engine::domain::acp::harnesses::{find_harness_binary, Harness, RUST_HARNESSES};

impl HadesNativeState {
    pub(crate) fn toggle_terminal_harnesses(&mut self) {
        self.terminal.harness_picker = if self.terminal.harness_picker.is_some() {
            None
        } else {
            Some(
                RUST_HARNESSES
                    .iter()
                    .filter(|h| {
                        h.terminal_args.is_some() && find_harness_binary(h.binary).is_some()
                    })
                    .map(|h| h.id)
                    .collect(),
            )
        };
    }

    pub(crate) fn launch_terminal_harness(&mut self, harness: &'static Harness) {
        let Some(args) = harness.terminal_args else {
            return;
        };
        let Some(binary) = find_harness_binary(harness.binary) else {
            self.toast_manager.push_info(&format!(
                "Install {} from {} to launch it here.",
                harness.name, harness.upstream
            ));
            return;
        };
        let title = format!("{} · {}", harness.name, self.terminal.sessions.len() + 1);
        let mut cwd = self.term_cwd();
        if !cwd.is_dir() {
            cwd = self.workspace_or_home();
        }
        match crate::terminal_pty::NativePtySession::spawn_harness(&cwd, &binary, args, &title) {
            Ok(session) => {
                self.terminal.sessions.push(Arc::new(session));
                self.terminal.select(self.terminal.sessions.len() - 1);
                self.terminal.warp_mode = false;
                self.terminal.harness_picker = None;
                self.set_bottom_tab(BottomPanelTab::Terminal);
                self.layout.focused = FocusedPanel::Terminal;
            }
            Err(error) => self.toast_manager.push_error(&error),
        }
    }
}
