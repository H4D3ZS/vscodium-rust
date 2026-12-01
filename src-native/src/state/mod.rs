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
mod tests_1;
#[cfg(test)]
mod tests_2;
#[cfg(test)]
mod tests_3;
#[cfg(test)]
mod tests_4;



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
