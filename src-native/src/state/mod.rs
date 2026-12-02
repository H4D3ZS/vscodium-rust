pub use ::engine::domain::shell::agent;
pub mod agent_profiles;
pub use ::engine::domain::shell::chat_store;
pub mod editor;
pub mod file_tree;
pub mod hooks;
pub mod specs;
mod types;
pub use types::*;
pub use loaders::{load_canvases, load_global_rules};
use loaders::{decode_image_file, resolve_workspace_root};
pub use devices::DeviceState;
pub use chats::TrajectoryState;
pub use lsp::LanguageState;
pub use automations::WhiteboardState;
pub use automations::AutomationState;
pub use settings::SettingsState;
pub use inference::InferenceState;
pub use model_routing::ModelState;
pub use chats::ChatState;
pub use workspace::WorkspaceState;
pub use tabs::EditorState;
pub use layout::LayoutState;
pub use find::FindState;
pub use terminal::TerminalState;
mod ai_prompt;
mod ai_stream;
mod automations;
mod chats;
mod cursor_ops;
mod devices;
mod document_style;
mod engine_events;
mod find;
mod inference;
mod kortex_launch;
mod init;
mod layout;
mod loaders;
mod local_models;
mod model_routing;
mod nav;
pub use nav::LineOp;
mod lsp;
mod session;
mod settings;
mod tabs;
mod terminal;
mod terminal_blocks;
mod terminal_harnesses;
mod terminal_keyboard;
mod terminal_input;
mod watch;
pub use watch::{refresh_dir, ConflictChoice};
mod text_capture;
mod threads;
mod web_research;
mod workspace;
pub(crate) mod native_ext;
mod workspace_rules;
pub use ::engine::domain::shell::usage_stats;

pub use agent::*;
pub use editor::*;
pub use file_tree::*;
pub use hooks::*;
pub use specs::*;

use crate::ui::markdown_blocks::stream_tail;
use crate::theme::Theme;
use crate::ui::context_menu::ContextMenuState;
use crate::ui::inline_edit::InlineEditState;
use crate::ui::toast::ToastManager;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use ::engine::domain::workspace::doc_preview;
use ::engine::services::AppServices;

pub use crate::domain::canvas::*;
pub use crate::domain::layout::{
    ActivityTab, BottomPanelTab, EmulatorSubTab, FocusedPanel, RightSidebarTab,
};

/// Hard ceiling (bytes) on a single turn's streamed answer / reasoning buffers.
/// A runaway local generation (the classic "wall of slashes" repetition) would
/// otherwise grow these unbounded for the whole 10-minute generation window and
/// OOM the process. A legitimate answer is well under this.
const STREAM_BUF_CAP: usize = 4 * 1024 * 1024;
const THOUGHT_BUF_CAP: usize = 2 * 1024 * 1024;
/// Bytes of a streaming buffer shown in the live bubble.
const STREAM_VIEW_BYTES: usize = 32 * 1024;
/// Chat messages drawn before "Show earlier messages".
const CHAT_WINDOW_MESSAGES: usize = 30;
/// Scrollback lines copied out of the emulator for the classic terminal view.

/// Append `s` to the mutex-guarded buffer, but never past `cap` bytes. Once the
/// cap is reached a one-time truncation marker is written and further input is
/// dropped — bounding memory without panicking on a char boundary.
fn append_capped(buf: &std::sync::Mutex<String>, s: &str, cap: usize) {
    if let Ok(mut b) = buf.lock() {
        if b.len() >= cap {
            return;
        }
        if b.len() + s.len() <= cap {
            b.push_str(s);
        } else {
            let mut room = cap - b.len();
            while room > 0 && !s.is_char_boundary(room) {
                room -= 1;
            }
            b.push_str(&s[..room]);
            b.push_str("\n…[truncated: exceeded in-memory stream cap]");
        }
    }
}

#[derive(Clone)]
pub struct HadesNativeState {
    pub services: Option<AppServices>,
    pub theme: Theme,

    /// Overrides the on-disk state directory (session/preferences/recent
    /// workspaces). Defaults to `~/.vscodium-rust`; tests point this at a
    /// temp dir so they never touch real user state.
    pub session_dir: Option<std::path::PathBuf>,
    pub layout: LayoutState,
    pub devices: DeviceState,
    pub visual: crate::panels::visual::VisualState,
    pub re: crate::panels::re::ReState,
    pub editor: EditorState,
    pub find: FindState,

    // Steering Rules & Hooks
    pub global_rules: String,
    pub agent_hooks: Vec<AgentHook>,

    // Specs & Spec-to-Code
    pub specs_prompt: String,
    pub specs_projects: Vec<SpecsProject>,
    pub active_specs_project_idx: Option<usize>,
    pub inference: InferenceState,
    pub models: ModelState,
    pub chat: ChatState,
    /// ACP agent picker/session (see `panels::acp_chat`).
    pub acp: crate::panels::acp_chat::AcpChatState,
    /// Local usage tally — turns, tokens, tool calls, time, per model. There is
    /// no quota to count against here; this is what the machine actually did.
    pub usage: usage_stats::UsageStats,
    pub automation: AutomationState,
    /// Newer release the last `/update` found, if any — drives the status-bar
    /// chip. `None` means "not checked" or "up to date"; the chip is absent
    /// either way, so nothing claims a check that never ran.
    pub update_available: Option<String>,
    pub update_url: Option<String>,
    pub whiteboard: WhiteboardState,
    /// Saved agent profiles (built-ins plus the user's own).
    pub agent_profiles: Vec<agent_profiles::AgentProfile>,
    /// Name of the profile currently applied.
    pub active_profile: String,
    /// Build Studio fields (bridge endpoint, key, prompt).
    pub build_studio: crate::panels::build_studio::BuildStudioFields,
    /// Remote-over-SSH connection fields (results live in the panel's slot).
    pub remote: crate::panels::remote::RemoteState,
    pub trajectory: TrajectoryState,
    /// Craft panel inputs (see `panels::craft`).
    pub craft: crate::panels::craft::CraftUi,
    pub workspace: WorkspaceState,

    // SCM and Search
    pub search: crate::panels::SearchState,
    pub scm: crate::panels::ScmState,

    // Problems, Output, and Debug Subsystems
    pub problems: crate::panels::ProblemsState,
    pub output: crate::panels::OutputState,
    pub debug: crate::panels::DebugState,
    pub test_explorer: crate::panels::TestExplorerState,
    pub markdown_preview: crate::panels::MarkdownPreviewState,
    pub run_configs: crate::panels::RunConfigsState,
    pub ports: crate::panels::PortsState,
    pub jobs: crate::panels::JobsState,
    pub debug_console: crate::panels::DebugConsoleState,
    pub logcat: crate::panels::LogcatState,
    pub browser: crate::panels::BrowserPanelState,
    pub vector_search: crate::panels::VectorSearchState,
    pub mcp_store: crate::panels::McpStoreState,
    pub outline: crate::panels::OutlineState,
    pub keybindings: crate::panels::KeybindingsState,
    pub canvases: Vec<CanvasSpec>,
    pub text_capture: TextFieldCapture,
    pub pending_tool_permission: Option<ToolPermissionRequest>,
    pub terminal: TerminalState,
    pub status_message: String,

    // Context Menu, Toast Notifications & Inline Edit
    pub context_menu: ContextMenuState,
    pub toast_manager: ToastManager,
    pub inline_edit: InlineEditState,
    pub inference_health: crate::ui::InferenceHealthState,
    /// Built-in local AI: first-run wizard and settings (see `panels::local_ai`).
    pub local_ai: crate::panels::local_ai::LocalAiState,
    pub settings: SettingsState,
    pub lang: LanguageState,

    // On-Demand Vision for Chat
    pub vision_chat_enabled: bool,

    // Open VSX & Extensions Subsystem
    pub vsx: crate::editor::vsx::manager::VsxManager,
    pub extensions_category: usize,
}

impl Default for HadesNativeState {
    fn default() -> Self {
        Self::new()
    }
}

impl HadesNativeState {

    // ── Conversation history ────────────────────────────────────────────────

    // ── Workflows ───────────────────────────────────────────────────────────

    // ── Automations ─────────────────────────────────────────────────────────

    // ── Usage tally ─────────────────────────────────────────────────────────

    // ── Whiteboard ──────────────────────────────────────────────────────────

    // ── Agent profiles ──────────────────────────────────────────────────────

    // ── Warp prompt line editing (caret-aware) ──────────────────────────────

    // ── Running Warp block control ──────────────────────────────────────────

}

#[cfg(test)]
mod editor_tests;
#[cfg(test)]
mod nav_tests;
#[cfg(test)]
mod tests_1;
#[cfg(test)]
mod tests_2;
#[cfg(test)]
mod tests_3;
#[cfg(test)]
mod tests_4;

