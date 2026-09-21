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
                "Direct3D 12 Accelerated · Integrated POSIX & PowerShell ConPTY".to_string(),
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

#[derive(Clone, Debug)]
pub struct WarpBlockUpdate {
    pub id: String,
    pub duration_ms: u64,
    pub exit_code: i32,
    pub lines: Vec<String>,
}

pub static WARP_EVENT_QUEUE: LazyLock<Mutex<Vec<WarpBlockUpdate>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));
