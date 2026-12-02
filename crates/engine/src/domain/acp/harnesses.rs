//! Rust coding harnesses available as locally installed processes.

pub struct Harness {
    pub id: &'static str,
    pub name: &'static str,
    pub binary: &'static str,
    pub upstream: &'static str,
    pub terminal_args: Option<&'static [&'static str]>,
    pub acp_args: Option<&'static [&'static str]>,
}

pub const RUST_HARNESSES: &[Harness] = &[
    Harness {
        id: "codex",
        name: "Codex",
        binary: "codex",
        upstream: "https://github.com/openai/codex",
        terminal_args: Some(&[]),
        acp_args: None,
    },
    Harness {
        id: "goose",
        name: "Goose",
        binary: "goose",
        upstream: "https://github.com/aaif-goose/goose",
        terminal_args: Some(&["session"]),
        acp_args: Some(&["acp"]),
    },
    Harness {
        id: "grok-build",
        name: "Grok Build",
        binary: "grok",
        upstream: "https://github.com/xai-org/grok-build",
        terminal_args: Some(&["--no-auto-update"]),
        acp_args: Some(&["--no-auto-update", "agent", "stdio"]),
    },
    Harness {
        id: "codewhale",
        name: "Codewhale",
        binary: "codewhale",
        upstream: "https://github.com/codewhale-hq/Codewhale",
        terminal_args: Some(&[]),
        acp_args: Some(&["serve", "--acp"]),
    },
    Harness {
        id: "basis",
        name: "Basis",
        binary: "basis",
        upstream: "https://github.com/oops-rs/basis",
        terminal_args: None,
        acp_args: Some(&["serve", "--acp"]),
    },
];

/// Resolve a tool from the user's configured executable paths, including Dock launches.
pub fn find_harness_binary(command: &str) -> Option<std::path::PathBuf> {
    core_kit::runtime_env::resolve_tool(&[command], None).filter(|p| p.is_absolute())
}
