//! Per-workspace breakpoint persistence (user config dir, never the workspace).

use super::state::{Breakpoint, DebugState};
use std::path::{Path, PathBuf};

/// Breakpoint files are small; refuse anything larger on load.
const MAX_FILE_BYTES: u64 = 1024 * 1024;

fn store_path(root: &Path) -> Option<PathBuf> {
    let dir = dirs::config_dir()?.join("vscodium-rust").join("debug");
    Some(dir.join(format!(
        "breakpoints-{}.json",
        dap::trust::workspace_id(root)
    )))
}

impl DebugState {
    /// Point the state at `root`, loading its saved breakpoints on change.
    /// Cheap enough for every tick: it compares paths and returns.
    pub fn bind_workspace(&mut self, root: &Path) {
        if self.workspace.as_deref() == Some(root) {
            return;
        }
        self.workspace = Some(root.to_path_buf());
        self.breakpoints = store_path(root).map(|p| load_file(&p)).unwrap_or_default();
        for bp in &mut self.breakpoints {
            bp.id = self.next_bp_id;
            self.next_bp_id += 1;
        }
    }

    pub(super) fn persist(&self) {
        let Some(path) = self.workspace.as_deref().and_then(store_path) else {
            return;
        };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let Ok(bytes) = serde_json::to_vec_pretty(&self.breakpoints) else {
            return;
        };
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, bytes).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}

fn load_file(path: &Path) -> Vec<Breakpoint> {
    core_kit::read_text_capped(path, MAX_FILE_BYTES)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn breakpoints_round_trip_through_json() {
        let mut d = DebugState::default();
        d.toggle_breakpoint("/w/a.rs", 3);
        d.breakpoints[0].condition = Some("x > 1".into());
        d.breakpoints[0].log_message = Some("hi {x}".into());
        let text = serde_json::to_string(&d.breakpoints).unwrap();
        let back: Vec<Breakpoint> = serde_json::from_str(&text).unwrap();
        assert_eq!(
            (
                back[0].line,
                back[0].condition.as_deref(),
                back[0].log_message.as_deref()
            ),
            (3, Some("x > 1"), Some("hi {x}"))
        );
    }
}
