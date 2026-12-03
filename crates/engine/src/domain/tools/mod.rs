//! Tools domain: the agent tool registry, schemas, dispatcher, and per-area
//! implementations. Split from the 8.5K-LOC ai_tools.rs — one struct
//! (`AiTools`), impl blocks distributed across submodules.

pub mod brief_tools;
pub mod browser_tools;
pub mod cua_tools;
pub mod dispatch;
pub mod file_edit_tools;
pub mod fs_tools;
pub mod git_tools;
pub mod kb_tools;
pub mod mobhunt_tools;
pub mod offense_web;
pub(crate) mod path_confine;
pub mod proxy_tools;
pub mod re_schemas;
pub mod re_tools;
pub mod recon_tools;
pub mod registry;
pub mod schemas;
pub mod search_tools;
pub mod secret_guard;
pub mod security_tools;
pub mod sentinel_tools;
pub mod shell;
pub mod task_store;
pub mod terminal_tools;
pub use core_kit::tool_paths; // moved to core-kit
pub mod web_edit;
pub mod web_tools;
pub mod websearch;
pub mod workflow_runner;
pub mod workflow_tools;

pub use registry::{AiTools, ToolDefinition};
pub use shell::ShellTranslator;

pub mod web_audit;
pub mod web_offense;
