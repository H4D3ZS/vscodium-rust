use crate::domain::capped::CappedLines;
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
/// records the duration and exit code. Live snapshots are taken only when the
/// UI drains (see `terminal_pty::drain_warp_events`), so they never pile up.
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

/// Final output and finish notices. Live output is not queued here.
pub static WARP_EVENT_QUEUE: LazyLock<Mutex<Vec<WarpEvent>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));

/// Caps on one block's retained output, so a runaway `yes` or a binary `cat`
/// does not grow the block without bound.
pub const MAX_BLOCK_LINES: usize = 5000;
pub const MAX_BLOCK_BYTES: usize = 2 * 1024 * 1024;
/// Longer lines are wrapped (PTY output) or clipped (builtins).
pub const MAX_BLOCK_LINE_BYTES: usize = 16 * 1024;

/// Most blocks kept in the scrollback.
pub const MAX_TERMINAL_BLOCKS: usize = 100;
/// Most output bytes kept across all blocks.
pub const MAX_TERMINAL_BLOCK_BYTES: usize = 16 * 1024 * 1024;

impl TerminalBlock {
    fn output_bytes(&self) -> usize {
        self.lines.iter().map(String::len).sum()
    }

    /// Whether the command or any output line contains `needle`, which must
    /// already be lowercase.
    pub fn matches_filter(&self, needle: &str) -> bool {
        contains_ignore_case(&self.command, needle)
            || self.lines.iter().any(|l| contains_ignore_case(l, needle))
    }
}

/// Case-insensitive `contains` that does not allocate for ASCII text.
fn contains_ignore_case(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    if haystack.is_ascii() {
        return haystack
            .as_bytes()
            .windows(needle.len())
            .any(|w| w.eq_ignore_ascii_case(needle.as_bytes()));
    }
    haystack.to_lowercase().contains(needle)
}

/// Apply the per-block output caps to lines produced in-process (the builtin
/// commands), which do not pass through a PTY.
pub fn cap_output(lines: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut capped = CappedLines::new(
        MAX_BLOCK_LINES,
        MAX_BLOCK_BYTES,
        MAX_BLOCK_LINE_BYTES,
    );
    for line in lines {
        capped.push(line);
    }
    capped.into_vec()
}

/// Evict the oldest finished blocks until both caps hold. Running blocks and
/// the newest block are never evicted.
pub fn cap_blocks(blocks: &mut Vec<TerminalBlock>, max_blocks: usize, max_bytes: usize) {
    let mut bytes: usize = blocks.iter().map(TerminalBlock::output_bytes).sum();
    while blocks.len() > max_blocks || bytes > max_bytes {
        let newest = blocks.len().saturating_sub(1);
        let Some(idx) = blocks[..newest].iter().position(|b| !b.is_running) else {
            break;
        };
        bytes -= blocks.remove(idx).output_bytes();
    }
}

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

    fn finished(id: &str, output: &str) -> TerminalBlock {
        let mut b = TerminalBlock::new(id.into(), "cmd".into(), PathBuf::new(), None);
        b.is_running = false;
        b.lines = vec![output.to_string()];
        b
    }

    #[test]
    fn cap_blocks_evicts_oldest_finished_by_count_and_bytes() {
        let ids = |v: &[TerminalBlock]| v.iter().map(|b| b.id.clone()).collect::<Vec<_>>();
        let mut blocks = vec![finished("a", "xx"), finished("b", "xx"), finished("c", "xx")];
        blocks[0].is_running = true;
        cap_blocks(&mut blocks, 2, 1000);
        assert_eq!(ids(&blocks), ["a", "c"]);

        let mut blocks = vec![finished("a", "xxxx"), finished("b", "xxxx"), finished("c", "xxxx")];
        cap_blocks(&mut blocks, 10, 8);
        assert_eq!(ids(&blocks), ["b", "c"]);
        cap_blocks(&mut blocks, 10, 0);
        assert_eq!(ids(&blocks), ["c"]);
    }

    #[test]
    fn filter_is_case_insensitive_for_ascii_and_unicode() {
        let b = finished("a", "Compiling Foo");
        assert!(b.matches_filter("compiling foo"));
        assert!(!b.matches_filter("bar"));
        assert!(finished("u", "ÉCHEC").matches_filter("échec"));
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

