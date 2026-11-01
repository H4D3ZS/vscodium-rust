use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};

#[derive(Clone, Debug)]
pub struct TerminalSession {
    pub id: String,
    pub name: String,
    pub cwd: String,
    pub lines: Vec<String>,
}

impl TerminalSession {
    pub fn new(id: String, name: String, cwd: String) -> Self {
        Self {
            id,
            name,
            cwd,
            lines: vec![
                "HADES Warp Terminal [Portable Shell Engine]".to_string(),
                "Native PTY session · POSIX shell & PowerShell ConPTY".to_string(),
                String::new(),
            ],
        }
    }
}

/// A Warp-style isolated command execution block
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalBlock {
    pub id: String,
    pub command: String,
    pub cwd: PathBuf,
    pub branch: Option<String>,
    pub timestamp: String,
    pub duration_ms: Option<u64>,
    pub exit_code: Option<i32>,
    pub is_running: bool,
    pub lines: Vec<String>,
    pub collapsed: bool,
}

impl TerminalBlock {
    pub fn new(id: String, command: String, cwd: PathBuf, branch: Option<String>) -> Self {
        let timestamp = chrono::Local::now().format("%H:%M:%S").to_string();
        Self {
            id,
            command,
            cwd,
            branch,
            timestamp,
            duration_ms: None,
            exit_code: None,
            is_running: true,
            lines: Vec::new(),
            collapsed: false,
        }
    }
}

/// A streaming update for a running Warp command block.
///
/// Replaced the old fire-once `WarpBlockUpdate`: a block now streams its output
/// live via `Output` snapshots while the command runs, then a single `Finish`
/// records the duration and exit code. The reader may emit many `Output`s; the
/// consumer coalesces to the last one per block id.
#[derive(Clone, Debug)]
pub enum WarpEvent {
    /// Full current snapshot of the block's output lines (replaces prior output).
    Output { id: String, lines: Vec<String> },
    /// The command finished.
    Finish {
        id: String,
        duration_ms: u64,
        exit_code: i32,
    },
}

pub static WARP_EVENT_QUEUE: LazyLock<Mutex<Vec<WarpEvent>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_terminal_session_new() {
        let session = TerminalSession::new(
            "term_1".to_string(),
            "PowerShell".to_string(),
            "C:\\Users\\hades\\Desktop".to_string(),
        );

        assert_eq!(session.id, "term_1");
        assert_eq!(session.name, "PowerShell");
        assert_eq!(session.cwd, "C:\\Users\\hades\\Desktop");
        assert_eq!(session.lines.len(), 3);
        assert!(session.lines[0].contains("HADES Warp Terminal"));
        assert!(session.lines[1].contains("Native PTY session"));
    }

    #[test]
    fn test_terminal_block_new() {
        let block = TerminalBlock::new(
            "blk_1".to_string(),
            "cargo build".to_string(),
            PathBuf::from("C:\\project"),
            Some("main".to_string()),
        );

        assert_eq!(block.id, "blk_1");
        assert_eq!(block.command, "cargo build");
        assert_eq!(block.cwd, PathBuf::from("C:\\project"));
        assert_eq!(block.branch.as_deref(), Some("main"));
        assert!(block.is_running);
        assert_eq!(block.exit_code, None);
        assert_eq!(block.duration_ms, None);
        assert!(block.lines.is_empty());
        assert!(!block.collapsed);
    }
}

