pub use ::engine::domain::shell::agent;
pub mod agent_profiles;
pub use ::engine::domain::shell::chat_store;
pub mod editor;
pub mod file_tree;
pub mod hooks;
pub mod specs;
mod ai_prompt;
mod automations;
mod chats;
mod cursor_ops;
mod engine_events;
mod inference;
mod init;
mod layout;
mod local_models;
mod lsp;
mod session;
mod settings;
mod tabs;
mod terminal;
mod terminal_blocks;
mod terminal_input;
mod workspace;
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

#[derive(Clone, Debug)]
pub struct ToolPermissionRequest {
    pub id: String,
    pub tool: String,
    pub args: String,
    pub level: String,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct EditorPreferences {
    pub tab_size: usize,
    pub word_wrap: bool,
    pub minimap: bool,
    pub bracket_pairs: bool,
    pub indent_guides: bool,
    pub sticky_scroll: bool,
    pub format_on_save: bool,
    pub inlay_hints: bool,
    /// Build Studio bridge endpoint. The API key is deliberately not stored
    /// here: settings.json is plain text, so the key lives only in memory for
    /// the session (or in the BUILD_BRIDGE_TOKEN env var).
    #[serde(default)]
    pub build_bridge_url: String,
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default = "default_font_size")]
    pub font_size: usize,
    #[serde(default = "default_line_numbers")]
    pub line_numbers: bool,
    #[serde(default = "default_telemetry")]
    pub telemetry: bool,
    #[serde(default = "default_shell")]
    pub default_shell: String,
    #[serde(default = "default_auto_approve_terminal")]
    pub auto_approve_terminal: bool,
    #[serde(default = "default_auto_approve_file_write")]
    pub auto_approve_file_write: bool,
    #[serde(default = "default_reasoning_effort")]
    pub reasoning_effort: String,
    #[serde(default)]
    pub auto_save: AutoSaveMode,
    #[serde(default = "default_agent_temperature")]
    pub agent_temperature: f32,
    #[serde(default = "default_agent_reasoning_budget")]
    pub agent_reasoning_budget: u32,
    #[serde(default)]
    pub block_outbound_network: bool,
    #[serde(default = "default_require_plan_approval")]
    pub require_plan_approval: bool,
    #[serde(default)]
    pub apex_engine_models: std::collections::HashMap<String, String>,
    #[serde(default = "default_show_welcome")]
    pub show_welcome_on_startup: bool,
}

fn default_show_welcome() -> bool {
    true
}

fn default_agent_temperature() -> f32 {
    0.2
}
fn default_agent_reasoning_budget() -> u32 {
    4096
}
fn default_require_plan_approval() -> bool {
    true
}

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
const CLASSIC_VISIBLE_LINES: usize = 2000;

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

/// Editor auto-save policy (VS Code files.autoSave parity).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Default)]
pub enum AutoSaveMode {
    #[default]
    Off,
    AfterDelay,
}

/// Which panel text field currently owns keyboard input.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TextFieldCapture {
    #[default]
    None,
    KeybindingsFilter,
    BrowserUrl,
    OutlineFilter,
    ProblemsFilter,
    TerminalFilter,
    TrajectoryFilter,
    RemoteHost,
    RemoteUser,
    RemotePort,
    RemotePath,
    RemoteCommand,
    BuildBridgeUrl,
    BuildBridgeKey,
    BuildPrompt,
    /// Display name for the attached/selected vphone guest.
    VphoneLabel,
    /// Pairing code pasted into the iPhone Emulator attach field.
    VphonePairing,
    /// Full-text search across saved conversations.
    HistorySearch,
    AutomationName,
    AutomationPrompt,
    AutomationSchedule,
}

impl AutoSaveMode {
    pub fn label(self) -> &'static str {
        match self {
            AutoSaveMode::Off => "Off",
            AutoSaveMode::AfterDelay => "After Delay",
        }
    }

    pub fn next(self) -> Self {
        match self {
            AutoSaveMode::Off => AutoSaveMode::AfterDelay,
            AutoSaveMode::AfterDelay => AutoSaveMode::Off,
        }
    }
}

fn default_theme() -> String {
    "Cursor Dark".to_string()
}
fn default_font_size() -> usize {
    14
}
fn default_line_numbers() -> bool {
    true
}
fn default_telemetry() -> bool {
    false
}
fn default_shell() -> String {
    "PowerShell".to_string()
}
fn default_auto_approve_terminal() -> bool {
    false
}
fn default_auto_approve_file_write() -> bool {
    true
}
fn default_reasoning_effort() -> String {
    "High".to_string()
}

impl Default for EditorPreferences {
    fn default() -> Self {
        Self {
            tab_size: 4,
            word_wrap: true,
            minimap: true,
            bracket_pairs: true,
            indent_guides: true,
            sticky_scroll: true,
            format_on_save: true,
            inlay_hints: true,
            theme: default_theme(),
            font_size: default_font_size(),
            line_numbers: default_line_numbers(),
            telemetry: default_telemetry(),
            default_shell: default_shell(),
            auto_approve_terminal: default_auto_approve_terminal(),
            auto_approve_file_write: default_auto_approve_file_write(),
            reasoning_effort: default_reasoning_effort(),
            auto_save: AutoSaveMode::default(),
            agent_temperature: default_agent_temperature(),
            agent_reasoning_budget: default_agent_reasoning_budget(),
            block_outbound_network: false,
            require_plan_approval: default_require_plan_approval(),
            apex_engine_models: std::collections::HashMap::new(),
            show_welcome_on_startup: default_show_welcome(),
            build_bridge_url: String::new(),
        }
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct OpenTabSession {
    pub path: String,
    #[serde(default)]
    pub cursor_row: usize,
    #[serde(default)]
    pub cursor_col: usize,
    #[serde(default)]
    pub scroll_row: usize,
    #[serde(default)]
    pub is_pinned: bool,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct WorkspaceSession {
    pub open_tabs: Vec<OpenTabSession>,
    pub active_tab_idx: Option<usize>,
    #[serde(default)]
    pub workspace_root: Option<PathBuf>,
    #[serde(default)]
    pub secondary_open_tabs: Vec<OpenTabSession>,
    #[serde(default)]
    pub secondary_active_tab_idx: Option<usize>,
    #[serde(default)]
    pub is_split_editor: bool,
    #[serde(default)]
    pub split_horizontal: bool,
    #[serde(default)]
    pub left_sidebar_open: bool,
    #[serde(default)]
    pub right_sidebar_open: bool,
    #[serde(default)]
    pub iphone_preview_open: bool,
    #[serde(default)]
    pub bottom_panel_open: bool,
    #[serde(default)]
    pub vision_chat_enabled: bool,
    #[serde(default = "default_sidebar_width")]
    pub sidebar_width: f32,
    #[serde(default = "default_right_sidebar_width")]
    pub right_sidebar_width: f32,
    #[serde(default = "default_iphone_preview_width")]
    pub iphone_preview_width: f32,
    #[serde(default = "default_bottom_panel_height")]
    pub bottom_panel_height: f32,
    #[serde(default = "default_activity_tab")]
    pub active_activity: ActivityTab,
    #[serde(default = "default_right_tab")]
    pub active_right_tab: RightSidebarTab,
    #[serde(default = "default_bottom_tab")]
    pub active_bottom_tab: BottomPanelTab,
}

fn default_sidebar_width() -> f32 {
    260.0
}
fn default_right_sidebar_width() -> f32 {
    460.0
}
fn default_iphone_preview_width() -> f32 {
    390.0
}
fn default_bottom_panel_height() -> f32 {
    240.0
}
fn default_activity_tab() -> ActivityTab {
    ActivityTab::Explorer
}
fn default_right_tab() -> RightSidebarTab {
    RightSidebarTab::AgentChat
}
fn default_bottom_tab() -> BottomPanelTab {
    BottomPanelTab::Terminal
}

/// State for the cross-platform mobile build/run panel. Build output and status
/// are plain data (Clone-safe); the long-running dev-server handle lives on the
/// view, not here.
#[derive(Clone, Debug, Default)]
pub struct MobileBuildState {
    /// Display name of the framework detected in the current workspace, if any.
    pub detected: Option<String>,
    /// Target platform toggle (true = iOS, false = Android).
    pub target_ios: bool,
    /// Build profile toggle (true = release, false = debug).
    pub release: bool,
    /// A build/run is currently streaming.
    pub is_building: bool,
    /// Streamed output lines: `(text, is_stderr)`, capped to the most recent.
    pub output: Vec<(String, bool)>,
    /// Final status line from the last build/run.
    pub last_status: Option<String>,
    /// A Metro/Expo dev server is running (handle held on the view).
    pub dev_server_running: bool,
}

impl MobileBuildState {
    /// Append a line, keeping only the most recent 1000.
    pub fn push_line(&mut self, text: String, is_stderr: bool) {
        self.output.push((text, is_stderr));
        let overflow = self.output.len().saturating_sub(1000);
        if overflow > 0 {
            self.output.drain(0..overflow);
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

    // Layout visibility toggles
    pub left_sidebar_open: bool,
    pub right_sidebar_open: bool,
    pub iphone_preview_open: bool,
    pub bottom_panel_open: bool,

    // Active tab selectors
    pub active_activity: ActivityTab,
    pub active_right_tab: RightSidebarTab,
    pub active_bottom_tab: BottomPanelTab,
    pub active_emulator_subtab: EmulatorSubTab,
    pub mobile_build: MobileBuildState,
    pub focused_panel: FocusedPanel,

    // Editor tabs & buffer state
    pub tabs: Vec<OpenTab>,
    pub active_tab_idx: Option<usize>,
    pub is_split_editor: bool,
    pub active_pane: usize,
    pub secondary_tabs: Vec<OpenTab>,
    pub active_secondary_tab_idx: Option<usize>,
    pub split_ratio: f32,
    pub split_horizontal: bool,

    // Editor Find Bar
    pub find_bar_open: bool,
    pub find_query: String,
    pub find_match_count: usize,
    pub find_case_sensitive: bool,
    pub find_regex: bool,
    pub find_whole_word: bool,
    pub replace_query: String,
    pub find_replace_mode: bool,

    // Steering Rules & Hooks
    pub global_rules: String,
    pub agent_hooks: Vec<AgentHook>,

    // Specs & Spec-to-Code
    pub specs_prompt: String,
    pub specs_projects: Vec<SpecsProject>,
    pub active_specs_project_idx: Option<usize>,

    // Kortex Services
    pub kortex_chunks_indexed: usize,
    pub kortex_indexing_status: String,
    pub kortex_kv_running: bool,

    // Inference Backend & Engine Runtime
    pub ai_inference_backend: String,
    pub kortex_server_running: bool,
    pub kortex_server_pid: Option<u32>,
    pub kortex_selected_model: String,
    pub claude_code_cli_enabled: bool,
    pub route_messages_via: String,
    pub openai_custom_url: String,
    pub inference_model_picker_open: bool,
    pub route_dropdown_open: bool,

    // AI Agent (Cursor-like) state
    pub agent_mode: String,
    pub agent_model: String,
    pub available_ai_models: Vec<String>,
    pub anthropic_api_key: String,
    pub openai_api_key: String,
    pub gemini_api_key: String,
    pub deepseek_api_key: String,
    pub modelscope_api_key: String,
    /// Live model listings per keyed provider, fetched from the provider's own
    /// /models endpoint (Sentient::list_models) — never hardcoded.
    pub byok_models: std::collections::HashMap<String, Vec<String>>,
    pub byok_models_loading: bool,
    pub byok_models_error: String,
    /// Provider explicitly recorded when the model was picked from the live
    /// BYOK listing. Routing trusts this over name-pattern guessing, so a pasted
    /// key always drives the cloud provider — no silent local fallback.
    pub agent_model_provider: Option<String>,
    pub reasoning_active: bool,
    pub composer_input: String,
    pub chat_messages: Vec<ChatMessage>,
    pub is_agent_thinking: bool,
    pub ai_turn: Arc<Mutex<AiTurnState>>,
    /// ACP agent picker/session (see `panels::acp_chat`).
    pub acp: crate::panels::acp_chat::AcpChatState,
    pub agent_threads: Vec<AgentThread>,
    pub active_thread_idx: usize,
    /// Conversation history has unsaved changes. A streaming answer mutates the
    /// transcript on every token, so the write is debounced rather than
    /// immediate (see `flush_chats_if_due`).
    pub chats_dirty: bool,
    pub chats_saved_at: Option<std::time::Instant>,
    /// Local usage tally — turns, tokens, tool calls, time, per model. There is
    /// no quota to count against here; this is what the machine actually did.
    pub usage: usage_stats::UsageStats,
    /// Last Computer Use probe result, shown in its panel. Cached because
    /// reading the display opens an input connection, which can raise an OS
    /// permission prompt — not something to do from a render tick.
    pub cua_probe: Option<String>,
    /// Search text for the conversation history. Empty means "list by recency",
    /// which is what the panel showed before search existed.
    pub history_query: String,
    /// Scheduled agent runs. Loaded from disk at startup; the render tick asks
    /// which are due.
    pub automations: Vec<::engine::domain::services::automation::Automation>,
    /// Draft fields for the automations panel.
    pub automation_draft_name: String,
    pub automation_draft_prompt: String,
    pub automation_draft_schedule: String,
    /// Last error from the draft, shown inline rather than as a toast that
    /// disappears before it is read.
    pub automation_draft_error: Option<String>,
    /// Throttles the due-check. Scanning the list every 16ms to compare unix
    /// seconds is pure waste.
    pub automation_checked_at: Option<std::time::Instant>,
    /// Show archived conversations in the thread list.
    pub show_archived_chats: bool,
    /// Newer release the last `/update` found, if any — drives the status-bar
    /// chip. `None` means "not checked" or "up to date"; the chip is absent
    /// either way, so nothing claims a check that never ran.
    pub update_available: Option<String>,
    pub update_url: Option<String>,
    /// Freehand whiteboard, persisted with the workspace.
    pub whiteboard: ::engine::domain::workspace::whiteboard::Board,
    pub whiteboard_color: u32,
    pub whiteboard_width: f32,
    /// A stroke is in progress, so pointer movement extends it.
    pub whiteboard_drawing: bool,
    /// Display name for the vphone guest, mirrored into the panel's slot so
    /// the shared text-capture mechanism can edit it.
    pub vphone_label: String,
    /// Pairing code typed/pasted into the iPhone Emulator attach field.
    pub vphone_pairing_draft: String,
    /// Saved agent profiles (built-ins plus the user's own).
    pub agent_profiles: Vec<agent_profiles::AgentProfile>,
    /// Name of the profile currently applied.
    pub active_profile: String,
    /// Highlighted row in the slash-command palette.
    pub slash_selected: usize,
    /// Model edits awaiting review, newest last.
    pub proposals: Vec<crate::panels::proposals::EditProposal>,
    /// Build Studio fields (bridge endpoint, key, prompt).
    pub build_studio: crate::panels::build_studio::BuildStudioFields,
    /// Remote-over-SSH connection fields (results live in the panel's slot).
    pub remote: crate::panels::remote::RemoteState,
    /// Trajectory panel: substring filter over the execution timeline.
    pub trajectory_filter: String,
    pub trajectory_failures_only: bool,
    /// Row indices whose detail (tool args/output, reasoning) is expanded.
    pub trajectory_expanded: std::collections::HashSet<usize>,
    pub is_yolo_mode: bool,
    pub is_continuous_mode: bool,
    pub model_picker_open: bool,
    pub mode_picker_open: bool,
    pub expanded_thoughts: std::collections::HashSet<usize>,
    pub live_thought_expanded: bool,
    pub copied_msg_idx: Option<usize>,
    /// Extra history revealed in the chat panel: thread id and message count.
    chat_revealed: Option<(String, usize)>,
    pub editing_msg_idx: Option<usize>,
    pub edit_msg_input: String,
    pub thinking_start_instant: Option<std::time::Instant>,

    // File tree & Workspace
    pub has_workspace: bool,
    pub workspace_root: PathBuf,
    pub recent_workspaces: Vec<PathBuf>,
    pub file_tree: Vec<FileNode>,
    pub explorer_create: Option<ExplorerCreateState>,
    pub is_reloading: bool,
    pub reloading_message: Option<String>,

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
    pub android_avds: Vec<String>,
    pub android_avds_loaded: bool,
    pub selected_avd: String,
    pub text_capture: TextFieldCapture,

    // Security & Trust
    pub workspace_trusted: bool,
    pub workspace_trust_dismissed: bool,
    pub pending_tool_permission: Option<ToolPermissionRequest>,

    // Terminal & Warp Blocks
    pub terminal_lines: Vec<String>,
    pub terminal_input: String,
    /// Caret position within `terminal_input`, as a byte index. Kept on a char
    /// boundary at all times so the Warp prompt supports real line editing
    /// (arrows, home/end, word ops) instead of append/backspace only.
    pub terminal_input_caret: usize,
    pub terminal_active_prompt: String,
    /// The visible screen with its colours, straight from the emulator.
    ///
    /// The renderer used to re-parse escape codes out of the text, which only
    /// worked because nothing interpreted them first. Now the emulator owns
    /// that, so the styles have to come from its cells instead.
    pub terminal_spans: Vec<Vec<crate::terminal_pty::TextRun>>,
    /// PTY revision last copied into the three fields above; 0 forces a copy.
    terminal_synced_revision: u64,
    pub pty: Option<Arc<crate::terminal_pty::NativePtySession>>,
    pub terminal_sessions: Vec<Arc<crate::terminal_pty::NativePtySession>>,
    pub active_terminal_idx: usize,
    pub terminal_blocks: Vec<crate::domain::terminal::TerminalBlock>,
    pub terminal_history: Vec<String>,
    pub terminal_history_idx: Option<usize>,
    pub terminal_warp_mode: bool,
    pub terminal_preferred_shell: String,
    /// Working directory for Warp-mode commands. Separate from `workspace_root`
    /// so a `cd` in the terminal moves only the terminal, not the whole IDE.
    /// Empty means "follow the workspace root" (see `term_cwd`).
    pub terminal_cwd: std::path::PathBuf,
    pub terminal_filter_query: String,
    pub terminal_show_filter: bool,
    pub hades_shell: crate::terminal_sh::HadesShell,
    pub status_message: String,

    // Context Menu, Toast Notifications & Inline Edit
    pub context_menu: ContextMenuState,
    pub toast_manager: ToastManager,
    pub inline_edit: InlineEditState,
    pub current_thought: Option<crate::ui::AiThought>,
    pub inference_health: crate::ui::InferenceHealthState,
    /// Built-in local AI: first-run wizard and settings (see `panels::local_ai`).
    pub local_ai: crate::panels::local_ai::LocalAiState,
    pub settings_category: usize,
    pub settings_item: usize,
    pub settings_search: String,
    pub default_tab_size: usize,
    pub format_on_save: bool,
    /// Agent sampling temperature — sent on every AiRequest (real setting,
    /// no longer hardcoded per mode).
    pub agent_temperature: f32,
    /// Reasoning / output token budget — sent as AiRequest.reasoning_budget.
    pub agent_reasoning_budget: u32,
    /// Security policy: force every AI request onto a localhost backend,
    /// regardless of provider hints or BYOK selections.
    pub block_outbound_network: bool,
    /// When true, agent turns carry a system directive to produce an
    /// implementation plan and wait for explicit user approval before edits.
    pub require_plan_approval: bool,
    /// Per-engine APEX model overrides (engine key → model id), applied to
    /// the backend orchestrator on startup and on change.
    pub apex_engine_models: std::collections::HashMap<String, String>,
    /// When false, an empty workspace shows the editor instead of the welcome screen.
    pub show_welcome_on_startup: bool,
    /// Auto-save policy; when `AfterDelay`, the active tab saves ~1s after it
    /// became dirty. `auto_save_dirty_since_ms` tracks the first dirty tick.
    pub auto_save: AutoSaveMode,
    pub auto_save_dirty_since_ms: Option<u64>,
    pub inlay_hints_enabled: bool,
    pub active_theme_name: String,
    pub editor_font_size: usize,
    pub line_numbers_enabled: bool,
    pub telemetry_enabled: bool,
    pub default_shell: String,
    pub agent_auto_approve_terminal: bool,
    pub agent_auto_approve_file_write: bool,
    pub agent_reasoning_effort: String,

    // Panel Dimensions & Splitter Resizing
    pub sidebar_width: f32,
    pub right_sidebar_width: f32,
    pub iphone_preview_width: f32,
    pub bottom_panel_height: f32,
    pub is_resizing_sidebar: bool,
    pub is_resizing_right_sidebar: bool,
    pub is_resizing_iphone_preview: bool,
    pub is_resizing_bottom_panel: bool,
    pub minimap_hover: Option<(usize, f32)>,

    // On-Demand Vision for Chat
    pub vision_chat_enabled: bool,

    // Hover Tooltip State
    pub hover_info: Option<crate::editor::engine::vsx::languages::HoverInfo>,
    pub hover_row: usize,

    // Open VSX & Extensions Subsystem
    pub vsx: crate::editor::vsx::manager::VsxManager,
    pub extensions_category: usize,

    // Standalone Pure Rust LSP Engine
    pub lsp: Arc<Mutex<crate::editor::engine::lsp::LspManager>>,

    // Ext-Host Sidecar Bridge
    pub ext_host: Arc<Mutex<crate::editor::engine::vsx::ext_host::ExtHostBridge>>,

    // LSP Advanced Language Features
    pub code_actions: crate::editor::engine::code_actions::CodeActionState,
    pub rename: crate::editor::engine::rename::RenameState,
    pub references: crate::editor::engine::references::ReferencesState,
    pub sticky_scroll: crate::editor::engine::sticky_scroll::StickyScrollModel,
    pub minimap: crate::editor::engine::minimap::MinimapModel,
    pub bracket_pairs: crate::editor::engine::bracket_pairs::BracketPairState,
    pub multi_cursor: crate::editor::engine::multi_cursor::MultiCursorState,
}

fn resolve_workspace_root(explicit: Option<PathBuf>) -> (Option<PathBuf>, bool) {
    if let Some(path) = explicit {
        if path.is_dir() {
            return (Some(path), true);
        } else if path.is_file() {
            return (path.parent().map(|p| p.to_path_buf()), true);
        }
    }
    // Check if we are running in active repository development mode
    if let Ok(current) = std::env::current_dir() {
        if current.join("src-native").exists()
            && (current.join("crates").join("engine").exists() || current.join("package.json").exists())
        {
            return (Some(current), true);
        }
    }
    // In installed release mode or when launched without CLI folder arguments, do not mount install directory
    (None, false)
}

pub fn load_canvases(root: &Path) -> Vec<CanvasSpec> {
    let dir = root.join(".agent").join("canvases");
    let mut fresh: Vec<CanvasSpec> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("json"))
                .unwrap_or(false)
            {
                if let Ok(content) = std::fs::read_to_string(&path) {
                    if let Ok(raw) = serde_json::from_str::<serde_json::Value>(&content) {
                        if let Some(spec) = normalize_canvas_spec(&raw) {
                            fresh.push(spec);
                        }
                    }
                }
            }
        }
    }
    fresh.sort_by(|a, b| a.title.cmp(&b.title));
    fresh
}

pub fn load_global_rules(root: &Path, has_workspace: bool) -> String {
    if !has_workspace {
        return String::new();
    }
    let mut parts: Vec<String> = Vec::new();
    if let Ok(c) = std::fs::read_to_string(root.join(".cursorrules")) {
        if !c.trim().is_empty() {
            parts.push(c);
        }
    }
    for dir in [
        root.join(".agents").join("rules"),
        root.join(".agent").join("rules"),
        root.join(".cursor").join("rules"),
    ] {
        if let Ok(entries) = std::fs::read_dir(&dir) {
            let mut files: Vec<std::path::PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_file())
                .collect();
            files.sort();
            for p in files {
                if let Ok(c) = std::fs::read_to_string(&p) {
                    let name = p
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("rules");
                    parts.push(format!("# {}\n{}", name, c));
                }
            }
        }
    }
    parts.join("\n\n")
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
mod tests {
    use super::{
        ActivityTab, AgentThread, AutoSaveMode, BottomPanelTab, ChatMessage, HadesNativeState,
        OpenTab, OpenTabSession, RightSidebarTab, WorkspaceSession,
    };

    /// A scheduled run is not something to create from a half-filled form, so
    /// the draft validates before anything is persisted.
    #[test]
    fn an_automation_draft_is_validated_before_it_is_saved() {
        use ::engine::domain::services::automation::Schedule;
        let mut state = HadesNativeState::new();
        // Point persistence at a temp dir so the test never touches the real
        // automations file.
        let dir = std::env::temp_dir().join(format!("auto-draft-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        state.session_dir = Some(dir.clone());
        state.automations.clear();

        // Nothing filled in.
        state.automation_draft_name.clear();
        state.automation_draft_prompt.clear();
        assert!(state.add_automation_from_draft().unwrap_err().contains("name"));

        state.automation_draft_name = "digest".into();
        assert!(state
            .add_automation_from_draft()
            .unwrap_err()
            .to_lowercase()
            .contains("what the agent should do"));

        state.automation_draft_prompt = "summarise the day".into();
        state.automation_draft_schedule = "whenever".into();
        assert!(state.add_automation_from_draft().is_err(), "bad schedule");
        assert!(state.automations.is_empty(), "nothing was saved");

        // A valid draft lands and clears the form.
        state.automation_draft_schedule = "daily 09:00".into();
        state.add_automation_from_draft().unwrap();
        assert_eq!(state.automations.len(), 1);
        assert_eq!(state.automations[0].name, "digest");
        assert_eq!(
            state.automations[0].schedule,
            Schedule::DailyAt { hour: 9, minute: 0 }
        );
        assert!(state.automation_draft_name.is_empty(), "form was cleared");

        // Round-trips through disk.
        state.automations.clear();
        state.load_automations();
        assert_eq!(state.automations.len(), 1);

        let id = state.automations[0].id.clone();
        state.toggle_automation(&id);
        assert!(!state.automations[0].enabled);
        state.remove_automation(&id);
        assert!(state.automations.is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Nothing may start a scheduled run on top of a turn the user is waiting
    /// for, and a fired automation must not immediately re-fire.
    #[test]
    fn a_due_automation_fires_once_and_never_during_a_live_turn() {
        use ::engine::domain::services::automation::{Automation, Schedule};
        let mut state = HadesNativeState::new();
        let dir = std::env::temp_dir().join(format!("auto-due-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        state.session_dir = Some(dir.clone());

        let long_ago = crate::state::chat_store::now_secs() - 86_400;
        state.automations = vec![Automation::new(
            "digest",
            "summarise",
            Schedule::EveryMinutes { minutes: 30 },
            long_ago,
        )];

        // Busy: no scheduled run may barge in.
        state.is_agent_thinking = true;
        state.automation_checked_at = None;
        assert!(state.due_automation().is_none());

        // Idle: it fires, exactly once — the run is stamped before it starts so
        // a crashing automation cannot loop.
        state.is_agent_thinking = false;
        state.automation_checked_at = None;
        let fired = state.due_automation();
        assert!(fired.is_some(), "should have fired");
        state.automation_checked_at = None;
        assert!(state.due_automation().is_none(), "must not re-fire");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Search hits are ranked, so reopening one has to go by id — selecting by
    /// position would open whichever conversation happened to sit there.
    #[test]
    fn a_conversation_is_reopened_by_id_not_by_position() {
        let mut state = HadesNativeState::new();
        state.agent_threads.clear();
        for (i, title) in ["first", "second", "third"].iter().enumerate() {
            state.create_agent_thread();
            if let Some(t) = state.agent_threads.last_mut() {
                t.title = (*title).into();
                t.id = format!("id-{i}");
            }
        }
        let target = "id-1".to_string();
        assert!(state.select_agent_thread_by_id(&target));
        assert_eq!(state.agent_threads[state.active_thread_idx].id, target);
        assert!(!state.select_agent_thread_by_id("id-does-not-exist"));
    }

    #[test]
    fn test_welcome_on_startup_preference_round_trips() {
        // Serialize + parse only: no HadesNativeState::new(), so this test never
        // touches the real ~/.vscodium-rust/settings.json.
        let truthy = crate::state::EditorPreferences {
            show_welcome_on_startup: true,
            ..crate::state::EditorPreferences::default()
        };
        let json = serde_json::to_string(&truthy).expect("serialize prefs");
        let parsed: crate::state::EditorPreferences = serde_json::from_str(&json).expect("parse prefs");
        assert!(parsed.show_welcome_on_startup);

        let falsy = crate::state::EditorPreferences {
            show_welcome_on_startup: false,
            ..crate::state::EditorPreferences::default()
        };
        let parsed2: crate::state::EditorPreferences =
            serde_json::from_str(&serde_json::to_string(&falsy).expect("serialize prefs"))
                .expect("parse prefs");
        assert!(!parsed2.show_welcome_on_startup);

        // Old settings files without the field still load (serde default = true).
        let legacy: crate::state::EditorPreferences =
            serde_json::from_str(r#"{"tab_size":4,"word_wrap":true,"minimap":true,"bracket_pairs":true,"indent_guides":true,"sticky_scroll":true,"format_on_save":false,"inlay_hints":true}"#)
                .expect("parse legacy prefs");
        assert!(legacy.show_welcome_on_startup);
    }

    #[test]
    fn test_state_tabs_lifecycle() {
        let mut state = HadesNativeState::new();
        let initial_tabs = state.tabs.len();

        // Create a temporary tab
        state.tabs.push(OpenTab::new(
            "foo.rs".into(),
            "foo.rs".into(),
            "hello world".into(),
        ));
        let new_idx = state.tabs.len() - 1;
        state.select_tab(new_idx);
        assert_eq!(state.active_tab_idx, Some(new_idx));
        assert_eq!(state.active_tab().unwrap().content(), "hello world");

        // Close tab
        state.close_tab(new_idx);
        assert_eq!(state.tabs.len(), initial_tabs);
    }

    /// A model picked from a live BYOK listing must route to that provider —
    /// never silently fall back to the local kortex/lemonade server.
    #[test]
    fn test_cloud_model_routing_explicit_provider() {
        let mut state = HadesNativeState::new();
        let temp_dir = std::env::temp_dir().join(format!(
            "vscodium_test_routing_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::create_dir_all(&temp_dir);
        state.session_dir = Some(temp_dir.clone());
        state.tabs.clear();

        // No explicit provider: an unrecognized name falls to the local
        // backend (legacy behavior for hand-typed names).
        let (p, url) = state.resolve_ai_provider_and_url("my-custom-finetune");
        assert_eq!(p, "kortex");
        assert_eq!(url.as_deref(), Some("http://127.0.0.1:8001"));

        // Picking from a live BYOK listing records the provider explicitly.
        state.set_cloud_agent_model("my-custom-finetune", "openai");
        assert_eq!(state.agent_model, "my-custom-finetune");
        assert_eq!(state.agent_model_provider.as_deref(), Some("openai"));
        let (p, url) = state.resolve_ai_provider_and_url("my-custom-finetune");
        assert_eq!(p, "openai");
        assert!(url.is_none(), "cloud providers carry no local inference_url");

        // The request builder must pass the cloud id through verbatim.
        let model_id = match &state.agent_model_provider {
            Some(_) => state.agent_model.clone(),
            None => HadesNativeState::resolve_ai_model_id(&state.agent_model),
        };
        assert_eq!(model_id, "my-custom-finetune");

        // Selecting a local model clears the explicit provider again.
        state.set_agent_model("Qwen3.5-4B-GGUF-Q5_K_M");
        assert!(state.agent_model_provider.is_none());

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_keyed_cloud_providers() {
        let mut state = HadesNativeState::new();
        let temp_dir = std::env::temp_dir().join(format!(
            "vscodium_test_keyed_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::create_dir_all(&temp_dir);
        state.session_dir = Some(temp_dir.clone());
        state.tabs.clear();

        // Neutralize any real keys stored on this machine so the test is
        // independent of developer state.
        state.anthropic_api_key.clear();
        state.openai_api_key.clear();
        state.gemini_api_key.clear();
        state.deepseek_api_key.clear();
        state.modelscope_api_key.clear();
        assert!(state.keyed_cloud_providers().is_empty());

        state.openai_api_key = "sk-test".into();
        state.anthropic_api_key = "sk-ant".into();
        let ids: Vec<&str> = state
            .keyed_cloud_providers()
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        assert_eq!(ids, vec!["anthropic", "openai"]);

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_close_agent_thread_bookkeeping() {
        let mut state = HadesNativeState::new();
        let temp_dir = std::env::temp_dir().join(format!(
            "vscodium_test_threads_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::create_dir_all(&temp_dir);
        state.session_dir = Some(temp_dir.clone());
        state.tabs.clear();
        state.agent_threads.clear();

        let thread = |id: &str, texts: &[&str]| AgentThread {
            id: id.to_string(),
            title: id.to_string(),
            created_at: String::new(),
            messages: texts.iter().map(|t| ChatMessage::user(*t)).collect(),
            ..Default::default()
        };
        state.agent_threads.push(thread("a", &["a1", "a2"]));
        state.agent_threads.push(thread("b", &["b1", "b2"]));
        state.agent_threads.push(thread("c", &["c1", "c2"]));
        state.agent_threads.push(thread("d", &["d1", "d2"]));
        state.active_thread_idx = 1;
        state.chat_messages = state.agent_threads[1].messages.clone();

        // Close a thread AFTER the active one: nothing shifts.
        state.close_agent_thread(2);
        assert_eq!(state.agent_threads.len(), 3);
        assert_eq!(state.active_thread_idx, 1);
        assert_eq!(state.agent_threads[1].id, "b");

        // Close a thread BEFORE the active one: active index shifts down.
        state.close_agent_thread(0);
        assert_eq!(state.agent_threads.len(), 2);
        assert_eq!(state.active_thread_idx, 0);
        assert_eq!(state.agent_threads[0].id, "b");

        // Close the ACTIVE thread: live transcript resyncs to the remaining
        // thread instead of bleeding the removed one's messages.
        state.close_agent_thread(0);
        assert_eq!(state.agent_threads.len(), 1);
        assert_eq!(state.agent_threads[0].id, "d");
        assert_eq!(state.chat_messages.len(), 2);
        assert_eq!(state.chat_messages[0].text, "d1");

        // Closing the last thread resets it to a fresh conversation.
        state.close_agent_thread(0);
        assert_eq!(state.agent_threads.len(), 1);
        assert!(state.agent_threads[0].messages.is_empty());
        assert!(state.chat_messages.is_empty());

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_auto_save_mode_cycle_and_prefs() {
        let mode = AutoSaveMode::default();
        assert_eq!(mode, AutoSaveMode::Off);
        assert_eq!(mode.label(), "Off");
        let next = mode.next();
        assert_eq!(next, AutoSaveMode::AfterDelay);
        assert_eq!(next.label(), "After Delay");
        assert_eq!(next.next(), AutoSaveMode::Off);
    }

    #[test]
    fn test_state_find_bar() {
        let mut state = HadesNativeState::new();
        assert!(!state.find_bar_open);

        state.toggle_find_bar();
        assert!(state.find_bar_open);

        // Put a tab with text to find
        state.tabs.push(OpenTab::new(
            "test.rs".into(),
            "test.rs".into(),
            "fn foo() { foo(); }".into(),
        ));
        state.active_tab_idx = Some(state.tabs.len() - 1);

        state.find_query = "foo".into();
        state.update_find_matches();
        assert_eq!(state.find_match_count, 2);
    }

    #[test]
    fn test_state_hooks() {
        let mut state = HadesNativeState::new();
        let initial_len = state.agent_hooks.len();

        state.add_hook("*.rs", "lint rules");
        assert_eq!(state.agent_hooks.len(), initial_len + 1);

        let hook_id = state.agent_hooks.last().unwrap().id.clone();
        assert!(state.agent_hooks.last().unwrap().enabled);

        state.toggle_hook(&hook_id);
        assert!(
            !state
                .agent_hooks
                .iter()
                .find(|h| h.id == hook_id)
                .unwrap()
                .enabled
        );

        state.delete_hook(&hook_id);
        assert_eq!(state.agent_hooks.len(), initial_len);
    }

    #[test]
    fn test_state_activity_and_sidebars() {
        let mut state = HadesNativeState::new();
        state.set_activity(ActivityTab::Search);
        assert_eq!(state.active_activity, ActivityTab::Search);
        assert!(state.left_sidebar_open);

        // Setting same activity toggles sidebar closed
        state.set_activity(ActivityTab::Search);
        assert!(!state.left_sidebar_open);

        // Setting different activity opens it again
        state.set_activity(ActivityTab::Explorer);
        assert!(state.left_sidebar_open);
        assert_eq!(state.active_activity, ActivityTab::Explorer);
    }

    #[test]
    fn test_state_resizing() {
        let mut state = HadesNativeState::new();
        state.sidebar_width = 260.0;
        state.right_sidebar_width = 360.0;
        state.bottom_panel_height = 240.0;

        // Sidebar resizing
        state.resize_sidebar(50.0);
        assert_eq!(state.sidebar_width, 310.0);
        state.resize_sidebar(-300.0); // clamped to min 160.0
        assert_eq!(state.sidebar_width, 160.0);
        state.resize_sidebar(1000.0); // clamped to max 600.0
        assert_eq!(state.sidebar_width, 600.0);

        // Right sidebar resizing
        state.resize_right_sidebar(100.0);
        assert_eq!(state.right_sidebar_width, 460.0);
        state.resize_right_sidebar(-500.0); // clamped to min 220.0
        assert_eq!(state.right_sidebar_width, 220.0);
        state.resize_right_sidebar(1000.0); // clamped to max 700.0
        assert_eq!(state.right_sidebar_width, 700.0);

        // Bottom panel resizing
        state.resize_bottom_panel(60.0);
        assert_eq!(state.bottom_panel_height, 300.0);
        state.resize_bottom_panel(-400.0); // clamped to min 100.0
        assert_eq!(state.bottom_panel_height, 100.0);
        state.resize_bottom_panel(900.0); // clamped to max 600.0
        assert_eq!(state.bottom_panel_height, 600.0);
    }

    #[test]
    fn test_state_extensions_integration() {
        let mut state = HadesNativeState::new();
        assert_eq!(state.extensions_category, 0); // Default to Marketplace
        // Marketplace results are empty until a real Open VSX search runs.
        assert!(state.vsx.marketplace_results.is_empty());

        // Switch categories
        state.extensions_category = 1; // Installed
        assert_eq!(state.extensions_category, 1);
        state.extensions_category = 2; // MCP
        assert_eq!(state.extensions_category, 2);
        state.extensions_category = 3; // Skills
        assert_eq!(state.extensions_category, 3);

        // Search query and hover fields
        state.vsx.search_query = "rust".to_string();
        assert_eq!(state.vsx.search_query, "rust");
        assert!(state.hover_info.is_none());
    }

    #[test]
    fn test_state_split_editor() {
        let mut state = HadesNativeState::new();
        state.tabs.push(OpenTab::new(
            "main.rs".into(),
            "main.rs".into(),
            "fn main() {}".into(),
        ));
        state.active_tab_idx = Some(0);

        assert!(!state.is_split_editor);
        assert_eq!(state.active_pane, 0);

        // Split editor (Ctrl+\)
        state.split_editor();
        assert!(state.is_split_editor);
        assert_eq!(state.active_pane, 1);
        assert_eq!(state.secondary_tabs.len(), 1);
        assert_eq!(state.secondary_tabs[0].title, "main.rs");
        assert_eq!(state.active_secondary_tab_idx, Some(0));

        // Active tab should point to secondary tab while in pane 1
        assert_eq!(state.active_tab().unwrap().title, "main.rs");

        // Focus pane 0 (Ctrl+1)
        state.focus_pane(0);
        assert_eq!(state.active_pane, 0);
        assert_eq!(state.active_tab().unwrap().title, "main.rs");

        // Focus pane 1 (Ctrl+2)
        state.focus_pane(1);
        assert_eq!(state.active_pane, 1);

        // Toggle split orientation
        assert!(!state.split_horizontal);
        state.split_editor(); // already split -> toggles orientation
        assert!(state.split_horizontal);

        // Close secondary tab collapses split back to single editor
        state.close_secondary_tab(0);
        assert!(!state.is_split_editor);
        assert_eq!(state.active_pane, 0);
        assert!(state.secondary_tabs.is_empty());
    }

    #[test]
    fn test_state_multi_cursor_and_word_highlight() {
        let mut state = HadesNativeState::new();
        state.tabs.push(OpenTab::new(
            "test.rs".into(),
            "test.rs".into(),
            "let apple = 1;\nlet orange = apple + 2;\nlet total = apple;".into(),
        ));
        let tab_idx = state.tabs.len() - 1;
        state.active_tab_idx = Some(tab_idx);

        // Word occurrence highlights toggle
        assert!(state.multi_cursor.highlight_occurrences);
        state.toggle_word_highlight();
        assert!(!state.multi_cursor.highlight_occurrences);
        state.toggle_word_highlight();
        assert!(state.multi_cursor.highlight_occurrences);

        // Put cursor inside 'apple' on line 0
        if let Some(tab) = state.active_tab_mut() {
            tab.model.set_cursor(0, 6);
        }

        // Add next occurrence (Ctrl+D): 1st selects 'apple'
        assert!(state.add_next_occurrence());
        // 2nd adds 'apple' on line 1
        assert!(state.add_next_occurrence());
        assert_eq!(state.active_tab().unwrap().model.cursors.secondary.len(), 1);

        // 3rd adds 'apple' on line 2
        assert!(state.add_next_occurrence());
        assert_eq!(state.active_tab().unwrap().model.cursors.secondary.len(), 2);

        // Cursor undo (Ctrl+U)
        assert!(state.cursor_undo());
        assert_eq!(state.active_tab().unwrap().model.cursors.secondary.len(), 1);

        // Clear secondary cursors
        if let Some(tab) = state.active_tab_mut() {
            tab.clear_secondary_cursors();
        }
        assert_eq!(state.active_tab().unwrap().model.cursors.secondary.len(), 0);

        // Select all occurrences (Ctrl+Shift+L)
        if let Some(tab) = state.active_tab_mut() {
            tab.model.set_cursor(0, 6);
        }
        let count = state.select_all_occurrences();
        assert_eq!(count, 3);
        assert_eq!(
            state
                .active_tab()
                .unwrap()
                .model
                .cursors
                .all_selections()
                .len(),
            3
        );
    }

    #[test]
    fn test_state_output_channel_logging() {
        let mut state = HadesNativeState::new();
        state.log_output("Tasks", "Building workspace crate...");
        state.log_output("Tasks", "Build succeeded with zero errors.");

        state.output.active_channel = "Tasks".to_string();
        let lines = state.output.active_lines();
        assert!(lines
            .iter()
            .any(|l| l.contains("Building workspace crate...")));
        assert!(lines
            .iter()
            .any(|l| l.contains("Build succeeded with zero errors.")));

        // Clear channel
        state.output.clear_active();
        assert!(state.output.active_lines().is_empty());
    }

    #[test]
    fn test_state_debug_breakpoints_and_watch() {
        let mut state = HadesNativeState::new();
        let file = "src-native/src/main.rs";

        // Toggle breakpoint
        let added = state.debug.toggle_breakpoint(file, 200);
        assert!(added);
        assert!(state.debug.has_breakpoint_at(file, 200));

        // Toggle off
        let added_again = state.debug.toggle_breakpoint(file, 200);
        assert!(!added_again);
        assert!(!state.debug.has_breakpoint_at(file, 200));

        // Watch expressions
        state.debug.add_watch("state.active_pane");
        assert_eq!(
            state.debug.watch_expressions.last().unwrap().expression,
            "state.active_pane"
        );
        let initial_len = state.debug.watch_expressions.len();
        state.debug.remove_watch(initial_len - 1);
        assert_eq!(state.debug.watch_expressions.len(), initial_len - 1);
    }

    #[test]
    fn test_state_problems_aggregation() {
        let mut state = HadesNativeState::new();
        state.tabs.push(OpenTab::new(
            "src/example.rs".into(),
            "example.rs".into(),
            "fn main() { let x = 5; }".into(),
        ));
        let tab_idx = state.tabs.len() - 1;
        state.tabs[tab_idx].model.diagnostics.push(
            crate::editor::engine::decorations::DiagnosticMarker {
                row: 0,
                start_col: 17,
                end_col: 18,
                severity: crate::editor::engine::decorations::DiagnosticSeverity::Warning,
                message: "unused variable: `x`".to_string(),
                source: "rust-analyzer".to_string(),
            },
        );

        let diags = crate::panels::problems::collect_all_diagnostics(&state);
        assert!(diags
            .iter()
            .any(|d| d.message.contains("unused variable: `x`")));
    }

    #[test]
    fn test_test_explorer_lifecycle() {
        use crate::panels::test_explorer::{TestCase, TestStatus, TestSuite};

        let mut state = HadesNativeState::new();
        assert!(state.test_explorer.suites.is_empty());

        state.test_explorer.apply_suites(vec![TestSuite {
            file: "src/lib.rs".to_string(),
            relative_path: "lib.rs".to_string(),
            collapsed: false,
            tests: vec![
                TestCase {
                    id: "a".to_string(),
                    name: "test_a".to_string(),
                    file: "src/lib.rs".to_string(),
                    line: 1,
                    status: TestStatus::Passed,
                    duration_ms: Some(1),
                },
                TestCase {
                    id: "b".to_string(),
                    name: "test_b".to_string(),
                    file: "src/lib.rs".to_string(),
                    line: 9,
                    status: TestStatus::Failed,
                    duration_ms: Some(2),
                },
            ],
        }]);

        assert_eq!(state.test_explorer.suites.len(), 1);
        assert_eq!(state.test_explorer.total_passed, 1);
        assert_eq!(state.test_explorer.total_failed, 1);
    }

    #[test]
    fn test_workspace_trust_and_permission_lifecycle() {
        let mut state = HadesNativeState::new();
        assert!(state.workspace_trusted);
        assert!(!state.workspace_trust_dismissed);
        assert!(state.pending_tool_permission.is_none());

        // Revoke trust
        state.workspace_trusted = false;
        assert!(!state.workspace_trusted);

        // Trust folder
        state.trust_workspace();
        assert!(state.workspace_trusted);
        assert!(state.workspace_trust_dismissed);

        // Tool permission request in non-YOLO mode
        state.is_yolo_mode = false;
        state.request_tool_permission(
            "req_1".to_string(),
            "run_command".to_string(),
            "cargo build".to_string(),
            "dangerous".to_string(),
        );
        assert!(state.pending_tool_permission.is_some());
        assert_eq!(
            state.pending_tool_permission.as_ref().unwrap().tool,
            "run_command"
        );

        // Allow permission
        state.respond_tool_permission("req_1", true);
        assert!(state.pending_tool_permission.is_none());
        assert!(state.status_message.contains("permitted"));
    }

    #[test]
    fn test_markdown_preview_state_toggle() {
        let mut state = HadesNativeState::new();
        assert!(!state.markdown_preview.is_open);

        state.toggle_markdown_preview();
        assert!(state.markdown_preview.is_open);

        state.toggle_markdown_preview();
        assert!(!state.markdown_preview.is_open);
    }

    #[test]
    fn test_run_configs_state_lifecycle() {
        let mut state = HadesNativeState::new();
        // Discovered default tasks or parsed workspace tasks should exist
        assert!(!state.run_configs.tasks.is_empty());
        assert!(!state.run_configs.launch_configs.is_empty());

        let initial_selected = state.run_configs.selected_launch_config();
        assert!(initial_selected.is_some());

        // Cycle through launch configurations
        let count = state.run_configs.launch_configs.len();
        state.run_configs.selected_launch_index =
            (state.run_configs.selected_launch_index + 1) % count;
        assert!(state.run_configs.selected_launch_config().is_some());

        // Collapse toggles
        assert!(!state.run_configs.is_tasks_collapsed);
        state.run_configs.is_tasks_collapsed = true;
        assert!(state.run_configs.is_tasks_collapsed);

        // Status recording
        state.run_configs.last_status = Some(("build".to_string(), true, "ok".to_string()));
        assert_eq!(state.run_configs.last_status.as_ref().unwrap().0, "build");
    }

    /// Asserts the host port scan returns at least one listening port, which
    /// is a fact about the machine, not the code — it is empty in a sandbox or
    /// a container. Run with `cargo test -- --ignored` where a scan works.
    #[test]
    #[ignore = "requires a host port scan that returns at least one listening port"]
    fn test_ports_state_and_bottom_tab_lifecycle() {
        let mut state = HadesNativeState::new();
        // Lazy init keeps startup fast; refresh scans listening ports
        state.ports.refresh();
        assert!(!state.ports.listening_ports.is_empty());

        // Forward a port
        let initial_forward_count = state.ports.forwarded_ports.len();
        state
            .ports
            .forward_port(9999, Some("Custom Service".to_string()));
        assert_eq!(state.ports.forwarded_ports.len(), initial_forward_count + 1);

        // Switch bottom tab to Ports
        state.set_bottom_tab(BottomPanelTab::Ports);
        assert_eq!(state.active_bottom_tab, BottomPanelTab::Ports);
        assert_eq!(state.active_bottom_tab.id(), "ports");

        // Remove forward
        state.ports.unforward_port(9999);
        assert_eq!(state.ports.forwarded_ports.len(), initial_forward_count);
    }

    #[test]
    fn test_jobs_state_and_bottom_tab_lifecycle() {
        let mut state = HadesNativeState::new();
        let running_before = state.jobs.running_count();

        // Register job
        let id = state
            .jobs
            .register("Compile Shaders", "DX12 compute shaders", true);
        assert_eq!(state.jobs.running_count(), running_before + 1);

        // Switch bottom tab to Jobs
        state.set_bottom_tab(BottomPanelTab::Jobs);
        assert_eq!(state.active_bottom_tab, BottomPanelTab::Jobs);
        assert_eq!(state.active_bottom_tab.id(), "jobs");

        // Cancel job
        state.jobs.cancel(&id);
        assert_eq!(state.jobs.running_count(), running_before);
    }

    #[test]
    fn test_debug_console_state_and_bottom_tab_lifecycle() {
        let mut state = HadesNativeState::new();
        state.set_bottom_tab(BottomPanelTab::DebugConsole);
        assert_eq!(state.active_bottom_tab, BottomPanelTab::DebugConsole);
        assert_eq!(state.active_bottom_tab.id(), "debug_console");

        let status = state.debug.session_status.clone();
        state.debug_console.evaluate("40 + 2", &status);
        assert_eq!(state.debug_console.entries.last().unwrap().content, "42");
    }

    #[test]
    fn test_thought_process_state_lifecycle() {
        let mut state = HadesNativeState::new();
        assert!(state.current_thought.is_none());

        state.set_thought("Testing AST tree", "Generate code", Some(0.92));
        assert!(state.current_thought.is_some());
        let thought = state.current_thought.as_ref().unwrap();
        assert_eq!(thought.logic, "Testing AST tree");
        assert_eq!(thought.action, "Generate code");
        assert_eq!(thought.confidence, Some(0.92));

        state.clear_thought();
        assert!(state.current_thought.is_none());
    }

    #[test]
    fn test_inference_health_state_lifecycle() {
        let mut state = HadesNativeState::new();
        assert!(!state.inference_health.visible);

        state.toggle_inference_health();
        assert!(state.inference_health.visible);

        state.toggle_inference_health();
        assert!(!state.inference_health.visible);
    }

    #[test]
    fn test_mcp_store_state_lifecycle() {
        let mut state = HadesNativeState::new();
        assert_eq!(state.mcp_store.view, crate::panels::McpStoreView::Store);
        assert!(!state.mcp_store.catalog.is_empty());

        state.mcp_store.view = crate::panels::McpStoreView::Manage;
        assert_eq!(state.mcp_store.view, crate::panels::McpStoreView::Manage);

        // Servers come only from disk config or explicit installs, never seeds.
        let before = state.mcp_store.installed_servers.len();
        let fs_entry = state
            .mcp_store
            .catalog
            .iter()
            .find(|e| e.name == "Filesystem")
            .unwrap()
            .clone();
        state
            .mcp_store
            .install_entry(&fs_entry, std::collections::BTreeMap::new());
        assert!(state.mcp_store.is_installed("filesystem"));
        assert_eq!(state.mcp_store.installed_servers.len(), before + 1);
    }

    #[test]
    fn test_workspace_session_serialization_and_restore() {
        let session = WorkspaceSession {
            open_tabs: vec![
                OpenTabSession {
                    path: "src/main.rs".to_string(),
                    cursor_row: 10,
                    cursor_col: 4,
                    scroll_row: 5,
                    is_pinned: true,
                },
                OpenTabSession {
                    path: "Cargo.toml".to_string(),
                    cursor_row: 2,
                    cursor_col: 0,
                    scroll_row: 0,
                    is_pinned: false,
                },
            ],
            workspace_root: Some(std::path::PathBuf::from(".")),
            active_tab_idx: Some(1),
            secondary_open_tabs: vec![],
            secondary_active_tab_idx: None,
            is_split_editor: false,
            split_horizontal: false,
            left_sidebar_open: true,
            right_sidebar_open: false,
            iphone_preview_open: true,
            bottom_panel_open: true,
            sidebar_width: 280.0,
            right_sidebar_width: 350.0,
            iphone_preview_width: 380.0,
            bottom_panel_height: 250.0,
            vision_chat_enabled: false,
            active_activity: ActivityTab::Search,
            active_right_tab: RightSidebarTab::AgentStudio,
            active_bottom_tab: BottomPanelTab::Problems,
        };

        let json = serde_json::to_string_pretty(&session).expect("Serialize session");
        let restored: WorkspaceSession = serde_json::from_str(&json).expect("Deserialize session");

        assert_eq!(restored.open_tabs.len(), 2);
        assert_eq!(restored.open_tabs[0].path, "src/main.rs");
        assert_eq!(restored.open_tabs[0].cursor_row, 10);
        assert_eq!(restored.open_tabs[0].cursor_col, 4);
        assert_eq!(restored.open_tabs[0].scroll_row, 5);
        assert_eq!(restored.active_tab_idx, Some(1));
        assert_eq!(restored.sidebar_width, 280.0);
        assert_eq!(restored.bottom_panel_height, 250.0);
        assert_eq!(restored.active_activity, ActivityTab::Search);
        assert_eq!(restored.active_bottom_tab, BottomPanelTab::Problems);
        assert!(!restored.right_sidebar_open);
        assert!(restored.bottom_panel_open);
    }

    #[test]
    fn test_workspace_session_save_and_load_roundtrip() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let temp_dir = std::env::temp_dir().join(format!(
            "vscodium_test_session_{}_{}",
            std::process::id(),
            nanos
        ));
        let _ = std::fs::create_dir_all(&temp_dir);
        let session_file = temp_dir.join("test_session.json");

        let mut state = HadesNativeState::new();
        state.sidebar_width = 310.0;
        state.right_sidebar_width = 390.0;
        state.bottom_panel_height = 275.0;
        state.set_activity(ActivityTab::SourceControl);
        state.set_bottom_tab(BottomPanelTab::Output);

        // Save session directly to temp file
        state.save_session_to(&session_file);
        assert!(session_file.exists());

        // Load session back into fresh state
        let mut fresh = HadesNativeState::new();
        let restored = fresh.load_session_from(&session_file);
        assert!(restored);
        assert_eq!(fresh.sidebar_width, 310.0);
        assert_eq!(fresh.right_sidebar_width, 390.0);
        assert_eq!(fresh.bottom_panel_height, 275.0);
        assert_eq!(fresh.active_activity, ActivityTab::SourceControl);
        assert_eq!(fresh.active_bottom_tab, BottomPanelTab::Output);

        let _ = std::fs::remove_file(&session_file);
        let _ = std::fs::remove_dir(&temp_dir);
    }

    #[test]
    fn test_tab_pinning_lifecycle_and_persistence() {
        let mut state = HadesNativeState::new();
        let temp_dir = std::env::temp_dir().join(format!(
            "vscodium_test_pin_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::create_dir_all(&temp_dir);
        state.session_dir = Some(temp_dir.clone());
        state.tabs.clear();
        state.tabs.push(OpenTab::new(
            "src/main.rs".to_string(),
            "main.rs".to_string(),
            "fn main() {}".to_string(),
        ));
        state.tabs.push(OpenTab::new(
            "src/lib.rs".to_string(),
            "lib.rs".to_string(),
            "pub fn run() {}".to_string(),
        ));
        assert!(!state.tabs[0].is_pinned);
        assert!(!state.tabs[1].is_pinned);

        state.pin_tab(0);
        assert!(state.tabs[0].is_pinned);
        assert!(!state.tabs[1].is_pinned);

        state.toggle_pin_tab(1);
        assert!(state.tabs[1].is_pinned);

        state.unpin_tab(0);
        assert!(!state.tabs[0].is_pinned);
        assert!(state.tabs[1].is_pinned);

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_ternary_bonsai_resolution_and_routing() {
        // Test all name variants recognize as ternary bonsai
        let variants = [
            "Ternary-Bonsai-27B-Abliterated-LowDeg-Q2_0.gguf",
            "Ternary Bonsai 27B Abliterated",
            "user.Ternary-Bonsai-27B-Abliterated-LowDeg-GGUF-Q2_0",
            "Hikari07jp/Ternary-Bonsai-27B-Abliterated-LowDeg-GGUF",
            "ternary bonsai",
            "bonsai",
        ];

        for v in &variants {
            assert!(HadesNativeState::is_ternary_bonsai(v), "variant '{v}' should be recognized as ternary bonsai");
            let resolved = HadesNativeState::resolve_ai_model_id(v);
            assert_eq!(resolved, "Ternary-Bonsai-27B-Abliterated-LowDeg-Q2_0.gguf", "variant '{v}' should resolve to canonical GGUF name");
        }

        // Test that resolve_ai_provider_and_url always routes Ternary Bonsai to Kortex on 8001
        let state = HadesNativeState::new();
        for v in &variants {
            let (provider, url) = state.resolve_ai_provider_and_url(v);
            assert_eq!(provider, "kortex", "provider for '{v}' must be kortex");
            assert_eq!(url, Some("http://127.0.0.1:8001".to_string()), "inference url for '{v}' must be http://127.0.0.1:8001");
        }
    }

    /// Asserts `tartarus_0.5b_reflex_merged-Q8_0.gguf` is present on disk.
    /// That is a model download, not a code property. Run with
    /// `cargo test -- --ignored` on a machine that has the weights.
    #[test]
    #[ignore = "requires the tartarus 0.5b gguf to be present on disk"]
    fn test_tartarus_model_resolution_and_file_location() {
        let variants = [
            "Tartarus",
            "tartarus",
            "tartarus 0.5b",
            "Tartarus Reflex",
            "tartarus_0.5b_reflex_merged",
            "tartarus_0.5b_reflex_merged-Q8_0.gguf",
        ];

        for v in &variants {
            let resolved = HadesNativeState::resolve_ai_model_id(v);
            assert_eq!(resolved, "tartarus_0.5b_reflex_merged-Q8_0.gguf", "variant '{v}' should resolve to canonical GGUF name");
        }

        let state = HadesNativeState::new();
        for v in &variants {
            let (provider, url) = state.resolve_ai_provider_and_url(v);
            assert_eq!(provider, "kortex", "provider for '{v}' must be kortex");
            assert_eq!(url, Some("http://127.0.0.1:8001".to_string()), "inference url for '{v}' must be http://127.0.0.1:8001");
        }

        // Test locate_local_model_file on Tartarus model
        let found = state.locate_local_model_file("tartarus_0.5b_reflex_merged-Q8_0.gguf");
        assert!(found.is_some(), "tartarus_0.5b_reflex_merged-Q8_0.gguf should be found on disk");
        assert!(found.unwrap().is_file());
    }

    #[test]
    fn test_escha_model_resolution_and_file_location() {
        let variants = [
            "Escha",
            "escha",
            "escha 35b",
            "Escha 35B Abliterated",
            "Escha 35B Abliterated (Qwen3.6-35B-A3B ROCmFP2)",
            "Qwen3.6-35B-A3B-Escha-W2-ROCmFP2.gguf",
        ];

        for v in &variants {
            let resolved = HadesNativeState::resolve_ai_model_id(v);
            assert_eq!(resolved, "Qwen3.6-35B-A3B-Escha-W2-ROCmFP2.gguf", "variant '{v}' should resolve to canonical GGUF name");
        }

        let mut state = HadesNativeState::new();
        state.ai_inference_backend = "kortex".to_string();
        let (provider, url) = state.resolve_ai_provider_and_url("Qwen3.6-35B-A3B-Escha-W2-ROCmFP2.gguf");
        assert_eq!(provider, "kortex");
        assert_eq!(url, Some("http://127.0.0.1:8001".to_string()));

        // Also test Lemonade routing when backend is explicitly lemonade
        state.ai_inference_backend = "lemonade".to_string();
        state.kortex_server_running = false;
        let (provider_lem, url_lem) = state.resolve_ai_provider_and_url("Qwen3.6-35B-A3B-Escha-W2-ROCmFP2.gguf");
        assert_eq!(provider_lem, "lemonade");
        assert_eq!(url_lem, Some("http://127.0.0.1:13305".to_string()));

        // Test locate_local_model_file on the Escha model. This is
        // environment-coupled (the GGUF is a multi-GB download that most
        // contributors and CI won't have), so only assert file validity when it
        // is actually installed — the resolution/routing logic above is what
        // this test guarantees everywhere.
        match state.locate_local_model_file("Qwen3.6-35B-A3B-Escha-W2-ROCmFP2.gguf") {
            Some(found) => assert!(found.is_file()),
            None => eprintln!(
                "[skip] Escha GGUF not present on disk; skipping file-location assertion"
            ),
        }
    }

    #[test]
    fn test_block_outbound_network_forces_local_backend() {
        let mut state = HadesNativeState::new();
        state.set_cloud_agent_model("gpt-4o", "openai");
        let (p, _) = state.resolve_ai_provider_and_url("gpt-4o");
        assert_eq!(p, "openai");

        // Security policy overrides even an explicitly-selected cloud provider.
        state.block_outbound_network = true;
        state.ai_inference_backend = "lemonade".to_string();
        state.kortex_server_running = false;
        let (p, url) = state.resolve_ai_provider_and_url("gpt-4o");
        assert_eq!(p, "lemonade");
        assert_eq!(url.as_deref(), Some("http://127.0.0.1:13305"));

        // A kortex-backed local setup prefers the 8001 route.
        state.ai_inference_backend = "kortex".to_string();
        state.kortex_server_running = true;
        let (p, url) = state.resolve_ai_provider_and_url("gpt-4o");
        assert_eq!(p, "kortex");
        assert_eq!(url.as_deref(), Some("http://127.0.0.1:8001"));
    }

    #[test]
    fn test_purge_conversation_cache_removes_aim_and_clears_threads() {
        let temp_dir = std::env::temp_dir().join(format!(
            "vscodium_test_purge_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let aim_dir = temp_dir.join(".aim");
        let _ = std::fs::create_dir_all(&aim_dir);
        let _ = std::fs::write(aim_dir.join("session.aim"), b"{}");
        let _ = std::fs::write(aim_dir.join("keep.txt"), b"x");

        let mut state = HadesNativeState::new();
        state.workspace_root = temp_dir.clone();
        state.has_workspace = true;
        state.chat_messages.push(ChatMessage::user("hello"));

        let removed = state.purge_conversation_cache();
        assert_eq!(removed, 1, "one .aim file should be purged");
        assert!(!aim_dir.join("session.aim").exists());
        assert!(aim_dir.join("keep.txt").exists(), "non-.aim files stay");
        assert!(state.chat_messages.is_empty());

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_workspace_workflows_and_rules_scan() {
        let temp_dir = std::env::temp_dir().join(format!(
            "vscodium_test_wf_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let wf_dir = temp_dir.join(".agents").join("workflows");
        let rules_dir = temp_dir.join(".agents").join("rules");
        let _ = std::fs::create_dir_all(&wf_dir);
        let _ = std::fs::create_dir_all(&rules_dir);
        let _ = std::fs::write(
            wf_dir.join("deploy.md"),
            "# Deploy Pipeline\n- step one\n- step two\n- step three\n",
        );
        let _ = std::fs::write(rules_dir.join("style.md"), "# House Style\n");

        let mut state = HadesNativeState::new();
        state.workspace_root = temp_dir.clone();
        state.has_workspace = true;

        let workflows = state.workspace_workflows();
        assert_eq!(workflows.len(), 1);
        assert_eq!(workflows[0].0, "deploy");
        assert_eq!(workflows[0].1, "Deploy Pipeline");
        assert_eq!(workflows[0].2, 3, "three '- ' steps counted");

        let rules = state.workspace_rules();
        assert_eq!(rules.len(), 1);
        assert!(rules[0].0.ends_with("style.md"));
        assert_eq!(rules[0].1, "House Style");

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_sync_perplexity_research_query_cleaning() {
        assert!(HadesNativeState::sync_perplexity_research("@Web   ").is_none());
        assert!(HadesNativeState::sync_perplexity_research("   ").is_none());
        assert!(HadesNativeState::sync_perplexity_research("@Perplexity").is_none());
    }

    #[test]
    fn test_agent_mode_switching() {
        let mut state = HadesNativeState::new();
        let modes = ["Ask", "Agent", "Plan", "Security", "Fast", "Verify", "Autonomous"];
        for mode in modes {
            state.set_agent_mode(mode);
            assert_eq!(state.agent_mode, mode);
        }
    }

    #[test]
    fn test_agent_model_routing_lemonade_preservation() {
        let mut state = HadesNativeState::new();
        state.ai_inference_backend = "lemonade".to_string();

        // Selecting a GGUF / Tartarus model must not force kortex when user chose lemonade
        state.set_agent_model("tartarus_0.5b_reflex_merged-Q8_0.gguf");
        assert_eq!(state.ai_inference_backend, "lemonade");

        let (provider, url) = state.resolve_ai_provider_and_url("tartarus_0.5b_reflex_merged-Q8_0.gguf");
        assert_eq!(provider, "lemonade");
        assert_eq!(url.as_deref(), Some("http://127.0.0.1:13305"));

        // Switching to another model must not get misrouted to kortex:8001 via stale kortex_selected_model
        state.set_agent_model("Qwen3.5-4B-GGUF-Q5_K_M");
        let (provider2, url2) = state.resolve_ai_provider_and_url("Qwen3.5-4B-GGUF-Q5_K_M");
        assert_eq!(provider2, "lemonade");
        assert_eq!(url2.as_deref(), Some("http://127.0.0.1:13305"));
    }

    #[test]
    fn test_cross_platform_local_model_search_roots() {
        let root = std::path::Path::new("/tmp/test_workspace");
        let roots = HadesNativeState::local_model_search_roots(root);
        assert!(!roots.is_empty(), "local model search roots should never be empty");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn test_macos_system_wide_lemonade_hub_is_searched() {
        // Lemonade's macOS installer is system-wide and keeps its Hugging Face
        // hub outside the user's home, so a model pulled through it is invisible
        // to every per-user root. Asserting on the path, not on the disk, so the
        // test means the same on a machine without Lemonade installed.
        let roots = HadesNativeState::local_model_search_roots(std::path::Path::new("/tmp"));
        let expected = std::path::PathBuf::from("/Library/Application Support/lemonade/hub");
        assert!(
            roots.contains(&expected),
            "the system-wide Lemonade hub must be searched; roots were {roots:?}"
        );
    }

    #[test]
    fn test_dynamic_end_user_model_discovery_and_location() {
        let temp_dir = std::env::temp_dir().join(format!(
            "vscodium_test_models_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let models_dir = temp_dir.join("models");
        let _ = std::fs::create_dir_all(&models_dir);
        let custom_model = models_dir.join("user-downloaded-coder-7b-q4_k_m.gguf");
        let _ = std::fs::write(&custom_model, b"GGUF");

        let mut scanned = Vec::new();
        HadesNativeState::scan_dir_for_gguf(&temp_dir, &mut scanned, 0, 2);
        assert!(
            scanned.contains(&"user-downloaded-coder-7b-q4_k_m.gguf".to_string()),
            "user downloaded model should be found in models dir"
        );

        let mut state = HadesNativeState::new();
        state.workspace_root = temp_dir.clone();
        state.has_workspace = true;

        let located = state.locate_local_model_file("user-downloaded-coder-7b-q4_k_m.gguf");
        assert!(located.is_some(), "user downloaded model must be locatable");
        assert_eq!(located.unwrap(), custom_model);

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_workspace_session_save_and_restore_persistence() {
        let base = std::env::temp_dir().join(format!(
            "vscodium_session_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let ws_a = base.join("project_a");
        let ws_b = base.join("project_b");
        let sessions_dir = base.join("sessions");
        let _ = std::fs::create_dir_all(&ws_a);
        let _ = std::fs::create_dir_all(&ws_b);
        let _ = std::fs::create_dir_all(&sessions_dir);

        let file_a = ws_a.join("alpha.rs");
        let file_b = ws_b.join("beta.rs");
        let _ = std::fs::write(&file_a, "fn alpha() {}");
        let _ = std::fs::write(&file_b, "fn beta() {}");

        let mut state = HadesNativeState::new();
        state.session_dir = Some(sessions_dir.clone());

        // 1. Open Workspace A and open alpha.rs
        state.open_workspace(ws_a.clone());
        state.open_file(&file_a.to_string_lossy());
        assert_eq!(state.tabs.len(), 1);
        assert_eq!(state.tabs[0].title, "alpha.rs");
        state.save_session();

        // Verify that Workspace A dedicated session file was created
        let ws_a_file = state.workspace_session_file(&ws_a);
        assert!(ws_a_file.exists(), "workspace A session file must exist");

        // 2. Switch to Workspace B and open beta.rs
        state.open_workspace(ws_b.clone());
        assert_eq!(state.tabs.len(), 0, "new workspace B starts clean before opening files");
        state.open_file(&file_b.to_string_lossy());
        assert_eq!(state.tabs.len(), 1);
        assert_eq!(state.tabs[0].title, "beta.rs");
        state.save_session();

        let ws_b_file = state.workspace_session_file(&ws_b);
        assert!(ws_b_file.exists(), "workspace B session file must exist");

        // 3. Switch back to Workspace A: state must be seamlessly restored like VS Code!
        state.open_workspace(ws_a.clone());
        assert_eq!(state.tabs.len(), 1, "workspace A tabs must be restored");
        assert_eq!(state.tabs[0].title, "alpha.rs");
        assert_eq!(state.active_tab().unwrap().content(), "fn alpha() {}");

        // 4. Switch back to Workspace B: beta.rs must be restored!
        state.open_workspace(ws_b.clone());
        assert_eq!(state.tabs.len(), 1, "workspace B tabs must be restored");
        assert_eq!(state.tabs[0].title, "beta.rs");
        assert_eq!(state.active_tab().unwrap().content(), "fn beta() {}");

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn test_workspace_reload_refreshes_disk_state() {
        let base = std::env::temp_dir().join(format!(
            "vscodium_reload_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let ws = base.join("workspace");
        let sessions_dir = base.join("sessions");
        let _ = std::fs::create_dir_all(&ws);
        let _ = std::fs::create_dir_all(&sessions_dir);

        let test_file = ws.join("lib.rs");
        let _ = std::fs::write(&test_file, "const VERSION: &str = \"1.0.0\";");

        let mut state = HadesNativeState::new();
        state.session_dir = Some(sessions_dir);
        state.open_workspace(ws.clone());
        state.open_file(&test_file.to_string_lossy());
        assert_eq!(state.tabs[0].content(), "const VERSION: &str = \"1.0.0\";");

        // Simulate external editor or git checkout changing the file on disk
        let _ = std::fs::write(&test_file, "const VERSION: &str = \"2.0.0\";");

        // Reload workspace (workbench.action.reloadWindow)
        state.reload_workspace();
        assert_eq!(state.tabs[0].content(), "const VERSION: &str = \"2.0.0\";");

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn test_empty_workspace_create_new_file_and_folder() {
        let base = std::env::temp_dir().join(format!(
            "vscodium_create_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let ws = base.join("empty_workspace");
        let sessions_dir = base.join("sessions");
        let _ = std::fs::create_dir_all(&ws);
        let _ = std::fs::create_dir_all(&sessions_dir);

        let mut state = HadesNativeState::new();
        state.session_dir = Some(sessions_dir);
        state.open_workspace(ws.clone());

        assert!(state.has_workspace);
        assert!(state.file_tree.is_empty(), "newly opened empty folder has empty file tree");

        // Create folder
        state.create_new_folder("src");
        assert!(ws.join("src").is_dir());
        assert_eq!(state.file_tree.len(), 1);
        assert_eq!(state.file_tree[0].name, "src");

        // Create file inside folder
        state.create_new_file("src/main.rs");
        assert!(ws.join("src").join("main.rs").is_file());
        assert_eq!(state.tabs.len(), 1);
        assert_eq!(state.tabs[0].title, "main.rs");

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn test_close_workspace_and_reload_lifecycle() {
        let base = std::env::temp_dir().join(format!(
            "vscodium_close_ws_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let ws = base.join("project_alpha");
        let sessions_dir = base.join("sessions");
        let _ = std::fs::create_dir_all(&ws);
        let _ = std::fs::create_dir_all(&sessions_dir);

        let test_file = ws.join("main.rs");
        let _ = std::fs::write(&test_file, "fn main() { println!(\"alpha\"); }");

        let mut state = HadesNativeState::new();
        state.session_dir = Some(sessions_dir.clone());
        state.open_workspace(ws.clone());
        state.open_file(&test_file.to_string_lossy());
        assert!(state.has_workspace);
        assert_eq!(state.tabs.len(), 1);
        assert_eq!(state.tabs[0].title, "main.rs");
        assert!(state.is_reloading);

        // Reset reload flag to simulate transition end
        state.is_reloading = false;

        // Close workspace
        state.close_workspace();
        assert!(!state.has_workspace);
        assert_eq!(state.workspace_root, std::path::PathBuf::default());
        assert!(state.file_tree.is_empty());
        assert!(state.tabs.is_empty());
        assert!(state.is_reloading);

        // Re-open workspace and verify session persistence
        state.open_workspace(ws.clone());
        assert!(state.has_workspace);
        assert_eq!(state.tabs.len(), 1);
        assert_eq!(state.tabs[0].title, "main.rs");

        let _ = std::fs::remove_dir_all(&base);
    }
}



/// Decode an image file into a GPU-ready frame.
///
/// `RenderImage` wants BGRA while every decoder hands back RGBA, hence the
/// channel swap — the same one `ui::icons::get_app_icon` does.
fn decode_image_file(
    path: &Path,
) -> Result<(std::sync::Arc<gpui_kit::gpui::RenderImage>, u32, u32), String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let decoded = image::load_from_memory(&bytes).map_err(|e| e.to_string())?;
    let mut rgba = decoded.into_rgba8();
    let (w, h) = (rgba.width(), rgba.height());
    for px in rgba.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    let img = std::sync::Arc::new(gpui_kit::gpui::RenderImage::new(
        smallvec::SmallVec::from_elem(image::Frame::new(rgba), 1),
    ));
    Ok((img, w, h))
}
