pub use ::engine::domain::shell::agent;
pub mod agent_profiles;
pub use ::engine::domain::shell::chat_store;
pub mod editor;
pub mod file_tree;
pub mod hooks;
pub mod specs;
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
    /// Search box of the JSON visualiser.
    VisualSearch,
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
    pub visual: crate::panels::visual::VisualState,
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
    pub fn scan_dir_for_gguf(dir: &Path, models: &mut Vec<String>, depth: usize, max_depth: usize) {
        if depth > max_depth || !dir.is_dir() {
            return;
        }
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    Self::scan_dir_for_gguf(&path, models, depth + 1, max_depth);
                } else if let Some(ext) = path.extension() {
                    if ext.to_string_lossy().eq_ignore_ascii_case("gguf") {
                        if let Some(file_name) = path.file_name().and_then(|n| n.to_str()) {
                            // Filter out non-model vocab files
                            if file_name.starts_with("ggml-vocab") || file_name.starts_with("vocab-") {
                                continue;
                            }
                            if !models.contains(&file_name.to_string()) {
                                models.push(file_name.to_string());
                            }
                        }
                    }
                }
            }
        }
    }

    /// Cross-platform search roots where local LLM models (GGUF weights)
    /// may reside on Linux, macOS, or Windows.
    pub fn local_model_search_roots(workspace_root: &Path) -> Vec<PathBuf> {
        let mut roots: Vec<PathBuf> = Vec::new();

        // 1. Hugging Face cache across Linux, macOS, and Windows
        if let Ok(hf_home) = std::env::var("HF_HOME") {
            let p = PathBuf::from(hf_home).join("hub");
            if !roots.contains(&p) {
                roots.push(p);
            }
        }
        if let Some(cache) = dirs::cache_dir() {
            let p = cache.join("huggingface").join("hub");
            if !roots.contains(&p) {
                roots.push(p);
            }
        }
        if let Some(home) = dirs::home_dir() {
            let p = home.join(".cache").join("huggingface").join("hub");
            if !roots.contains(&p) {
                roots.push(p);
            }
        }
        if let Ok(user_profile) = std::env::var("USERPROFILE") {
            let p = PathBuf::from(user_profile).join(".cache").join("huggingface").join("hub");
            if !roots.contains(&p) {
                roots.push(p);
            }
        }

        // 2. Lemonade Server models
        if let Some(home) = dirs::home_dir() {
            let p = home.join(".lemonade").join("models");
            if !roots.contains(&p) {
                roots.push(p);
            }
        }
        if let Some(data_local) = dirs::data_local_dir() {
            let p = data_local.join("lemonade_server").join("models");
            if !roots.contains(&p) {
                roots.push(p);
            }
        }
        // The macOS installer is system-wide, not per-user: it sets HF_HOME to
        // `/Library/Application Support/lemonade` for its own daemon only, so a
        // model pulled through Lemonade lands in a root nothing else knows
        // about. Without this the picker reports "none found on disk" while the
        // machine's only GGUF sits right there.
        #[cfg(target_os = "macos")]
        {
            let p = PathBuf::from("/Library/Application Support/lemonade").join("hub");
            if !roots.contains(&p) {
                roots.push(p);
            }
        }

        // 3. LM Studio models
        if let Some(home) = dirs::home_dir() {
            let p = home.join(".cache").join("lm-studio").join("models");
            if !roots.contains(&p) {
                roots.push(p);
            }
        }
        if let Some(data_local) = dirs::data_local_dir() {
            let p = data_local.join("lm-studio").join("models");
            if !roots.contains(&p) {
                roots.push(p);
            }
        }

        // 4. Ollama models
        if let Ok(ollama_models) = std::env::var("OLLAMA_MODELS") {
            let p = PathBuf::from(ollama_models);
            if !roots.contains(&p) {
                roots.push(p);
            }
        }
        if let Some(home) = dirs::home_dir() {
            let p = home.join(".ollama").join("models");
            if !roots.contains(&p) {
                roots.push(p);
            }
        }

        // 5. App Data / User Data directories (VSCodium Rust & vscodium-rust)
        if let Some(data_local) = dirs::data_local_dir() {
            for name in ["VSCodium Rust", "vscodium-rust"] {
                let base = data_local.join(name);
                for sub in ["kortex", "models"] {
                    let p = base.join(sub);
                    if !roots.contains(&p) {
                        roots.push(p);
                    }
                }
                if !roots.contains(&base) {
                    roots.push(base);
                }
            }
        }
        if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
            let base = PathBuf::from(local_app).join("VSCodium Rust");
            for sub in ["kortex", "models"] {
                let p = base.join(sub);
                if !roots.contains(&p) {
                    roots.push(p);
                }
            }
            if !roots.contains(&base) {
                roots.push(base);
            }
        }
        if let Some(home) = dirs::home_dir() {
            let base = home.join(".vscodium-rust");
            for sub in ["kortex", "models"] {
                let p = base.join(sub);
                if !roots.contains(&p) {
                    roots.push(p);
                }
            }
        }

        // 6. Application Executable directory and parent roots
        if let Ok(exe) = std::env::current_exe() {
            let mut curr = exe.parent();
            for _ in 0..5 {
                if let Some(d) = curr {
                    if !roots.contains(&d.to_path_buf()) {
                        roots.push(d.to_path_buf());
                    }
                    curr = d.parent();
                } else {
                    break;
                }
            }
        }

        // 7. Workspace root and ancestor directories
        if workspace_root.is_dir()
            && !roots.contains(&workspace_root.to_path_buf()) {
                roots.push(workspace_root.to_path_buf());
            }
        if let Ok(cwd) = std::env::current_dir() {
            let mut curr = Some(cwd.as_path());
            for _ in 0..5 {
                if let Some(d) = curr {
                    if !roots.contains(&d.to_path_buf()) {
                        roots.push(d.to_path_buf());
                    }
                    curr = d.parent();
                } else {
                    break;
                }
            }
        }

        roots
    }

    /// Find a scanned GGUF's real file on disk, so the UI can say "on disk"
    /// or "missing" instead of guessing. Checks all cross-platform roots.
    pub fn locate_local_model_file(&self, file_name: &str) -> Option<PathBuf> {
        if file_name.is_empty() {
            return None;
        }
        let target = Path::new(file_name);
        if target.is_absolute() && target.is_file() {
            return Some(target.to_path_buf());
        }

        let roots = Self::local_model_search_roots(&self.workspace_root);

        // Dedicated resolution for Tartarus Reflex model
        if file_name.to_lowercase().contains("tartarus") {
            for root in &roots {
                for cand in [
                    root.join("models").join("tartarus_0.5b_reflex_merged-Q8_0.gguf"),
                    root.join("training").join("output").join("tartarus_0.5b_reflex_merged").join("tartarus_0.5b_reflex_merged-Q8_0.gguf"),
                    root.join("training").join("output").join("tartarus_0.5b_reflex_merged-Q8_0.gguf"),
                    root.join("kortex").join("tartarus_0.5b_reflex_merged-Q8_0.gguf"),
                    root.join("tartarus_0.5b_reflex_merged-Q8_0.gguf"),
                ] {
                    if cand.is_file() {
                        return Some(cand);
                    }
                }
            }
        }

        // General directory search across roots
        for root in &roots {
            for dir in [
                root.clone(),
                root.join("kortex"),
                root.join("models"),
                root.join("training").join("output"),
            ] {
                let direct = dir.join(file_name);
                if direct.is_file() {
                    return Some(direct);
                }
                if direct.is_dir() && (direct.join("config.json").is_file() || direct.join("model.safetensors").is_file()) {
                    return Some(direct);
                }
                // Check 1-level subdirectories for the target file
                if let Ok(entries) = std::fs::read_dir(&dir) {
                    for entry in entries.flatten() {
                        let sub = entry.path();
                        if sub.is_dir() {
                            let sub_file = sub.join(file_name);
                            if sub_file.is_file() {
                                return Some(sub_file);
                            }
                        }
                    }
                }
            }
        }

        // Hugging Face snapshot search across any hub directory
        for root in &roots {
            if root.file_name().map(|n| n == "hub").unwrap_or(false) && root.is_dir() {
                if let Ok(repos) = std::fs::read_dir(root) {
                    for repo in repos.flatten() {
                        let snaps = repo.path().join("snapshots");
                        let Ok(snapshot_dirs) = std::fs::read_dir(&snaps) else {
                            continue;
                        };
                        for snap in snapshot_dirs.flatten() {
                            let cand = snap.path().join(file_name);
                            if cand.is_file() {
                                return Some(cand);
                            }
                            if let Ok(files) = std::fs::read_dir(snap.path()) {
                                for f in files.flatten() {
                                    let fname = f.file_name().to_string_lossy().to_string();
                                    if fname.eq_ignore_ascii_case(file_name)
                                        || (file_name.to_lowercase().contains("escha")
                                            && fname.to_lowercase().contains("escha")
                                            && fname.to_lowercase().ends_with(".gguf"))
                                    {
                                        return Some(f.path());
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        None
    }

    /// Models actually present on disk across Linux, macOS, and Windows.
    /// Nothing is seeded: an empty result means no local GGUF was found.
    pub fn scan_local_gguf_models(workspace_root: &Path) -> Vec<String> {
        let mut models: Vec<String> = Vec::new();
        let roots = Self::local_model_search_roots(workspace_root);

        for root in &roots {
            if !root.is_dir() {
                continue;
            }
            if root.file_name().map(|n| n == "hub").unwrap_or(false) {
                // Hugging Face Hub directory: deep scan for snapshots/*.gguf
                Self::scan_dir_for_gguf(root, &mut models, 0, 5);
            } else {
                Self::scan_dir_for_gguf(root, &mut models, 0, 2);
                for sub in ["kortex", "models", "training/output"] {
                    let p = root.join(sub);
                    if p.is_dir() {
                        Self::scan_dir_for_gguf(&p, &mut models, 0, 2);
                    }
                }
            }
        }

        // Fallback check for Tartarus Reflex model if present in training outputs
        if workspace_root.is_dir() {
            let has_tartarus = models.iter().any(|m| m.contains("tartarus") && m.ends_with(".gguf"));
            if !has_tartarus {
                let cand = workspace_root
                    .join("training")
                    .join("output")
                    .join("tartarus_0.5b_reflex_merged")
                    .join("tartarus_0.5b_reflex_merged-Q8_0.gguf");
                if cand.is_file() {
                    models.push("tartarus_0.5b_reflex_merged-Q8_0.gguf".to_string());
                }
            }
        }

        // Deduplicate and filter out non-models
        models.retain(|m| !m.starts_with("ggml-vocab") && !m.starts_with("vocab-"));
        if models.iter().any(|m| m.contains("tartarus") && m.ends_with(".gguf")) {
            models.retain(|m| m != "tartarus_0.5b_reflex_merged");
        }
        models.dedup();
        models
    }


    /// Cloud models this machine can actually reach: one entry per provider
    /// whose API key is present. No key, no model.
    pub fn credentialed_cloud_models(&self) -> Vec<String> {
        let mut out = Vec::new();
        let has = |k: &str| !k.trim().is_empty();
        if has(&self.anthropic_api_key) {
            out.push("Claude (Anthropic API)".to_string());
        }
        if has(&self.openai_api_key) {
            out.push("GPT (OpenAI API)".to_string());
        }
        if has(&self.gemini_api_key) {
            out.push("Gemini (Google AI API)".to_string());
        }
        if has(&self.deepseek_api_key) {
            out.push("DeepSeek V3 (DeepSeek API)".to_string());
        }
        if has(&self.modelscope_api_key) {
            out.push("Qwen (ModelScope API)".to_string());
        }
        out
    }

    pub fn load_persisted_kortex_messages(workspace_root: &Path) -> Vec<ChatMessage> {
        let aim_path = workspace_root.join(".aim").join("memory.aim");
        if !aim_path.exists() {
            return Vec::new();
        }
        if let Ok(bytes) = std::fs::read(&aim_path) {
            let mut header_end = 0;
            let mut depth = 0;
            let mut in_string = false;
            let mut escaped = false;
            for (i, &b) in bytes.iter().enumerate() {
                if escaped { escaped = false; continue; }
                match b {
                    b'\\' => escaped = true,
                    b'"' => in_string = !in_string,
                    b'{' if !in_string => depth += 1,
                    b'}' if !in_string => {
                        depth -= 1;
                        if depth == 0 {
                            header_end = i + 1;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            if header_end > 0 {
                if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&bytes[..header_end]) {
                    if let Some(msgs_val) = val.get("kortex").and_then(|k| k.get("session_messages")).and_then(|m| m.as_array()) {
                        let mut msgs = Vec::new();
                        for item in msgs_val {
                            let role = item.get("role").and_then(|r| r.as_str()).unwrap_or("user");
                            if role == "system" {
                                continue;
                            }
                            let content_str = if let Some(s) = item.get("content").and_then(|c| c.as_str()) {
                                s.to_string()
                            } else if let Some(obj) = item.get("content").and_then(|c| c.as_object()) {
                                obj.get("Text").or_else(|| obj.get("text")).and_then(|v| v.as_str()).unwrap_or("").to_string()
                            } else {
                                String::new()
                            };
                            let trimmed = content_str.trim();
                            if trimmed.is_empty() {
                                continue;
                            }
                            // Guard: Skip if content is internal prompt preamble
                            if trimmed.starts_with("PROJECT ROOT:") || trimmed.starts_with("You are a coding agent") || trimmed.contains("Behaviour\n- Do the work") {
                                continue;
                            }
                            let is_user = role == "user";
                            let m = if is_user {
                                ChatMessage::user(content_str)
                            } else {
                                ChatMessage::assistant(content_str)
                            };
                            msgs.push(m);
                        }
                        return msgs;
                    }
                }
            }
        }
        Vec::new()
    }

    /// Permanently delete local agent conversation data: in-memory threads
    /// plus the workspace `.aim/` memory files that back persisted sessions.
    pub fn purge_conversation_cache(&mut self) -> usize {
        let mut removed = 0usize;
        let aim_dir = self.workspace_root.join(".aim");
        if aim_dir.is_dir() {
            if let Ok(entries) = std::fs::read_dir(&aim_dir) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.extension().map(|x| x == "aim").unwrap_or(false)
                        && std::fs::remove_file(&p).is_ok()
                    {
                        removed += 1;
                    }
                }
            }
        }
        self.chat_messages.clear();
        for t in &mut self.agent_threads {
            t.messages.clear();
        }
        self.active_thread_idx = 0;
        // Empty threads are dropped on save, so this also empties chats.json.
        self.flush_chats_now();
        let note = if removed == 0 {
            "Conversation cache cleared (no .aim memory files found).".to_string()
        } else {
            format!("Purged {removed} .aim memory file(s) and cleared all threads.")
        };
        self.toast_manager.push_success(&note);
        removed
    }

    /// Real agent skills: workflow definitions discovered in the workspace,
    /// mirroring the backend WorkflowEngine scan (`.agents/workflows` and the
    /// legacy `.agent/workflows` directory). Returns (name, description, steps).
    pub fn workspace_workflows(&self) -> Vec<(String, String, usize)> {
        let mut out: Vec<(String, String, usize)> = Vec::new();
        if !self.has_workspace {
            return out;
        }
        for dir in [
            self.workspace_root.join(".agents").join("workflows"),
            self.workspace_root.join(".agent").join("workflows"),
        ] {
            let entries = match std::fs::read_dir(&dir) {
                Ok(e) => e,
                Err(_) => continue,
            };
            for entry in entries.flatten() {
                let p = entry.path();
                if !p.is_file() || !p.extension().map(|x| x == "md").unwrap_or(false) {
                    continue;
                }
                let Ok(content) = std::fs::read_to_string(&p) else {
                    continue;
                };
                let name = p
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default();
                if out.iter().any(|(n, _, _)| *n == name) {
                    continue;
                }
                let desc = content
                    .lines()
                    .find(|l| l.starts_with("# "))
                    .map(|l| l[2..].trim().to_string())
                    .unwrap_or_default();
                let steps = content.lines().filter(|l| {
                    let t = l.trim_start();
                    t.starts_with("- ") || t.starts_with("* ")
                }).count();
                out.push((name, desc, steps));
            }
        }
        out
    }

    /// Real agent steering: rule files discovered in the workspace rule
    /// directories the backend scans (`.agents/rules`, `.agent/rules`,
    /// `.cursor/rules`). Returns (file, first-line-title).
    pub fn workspace_rules(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        if !self.has_workspace {
            return out;
        }
        for dir in [
            self.workspace_root.join(".agents").join("rules"),
            self.workspace_root.join(".agent").join("rules"),
            self.workspace_root.join(".cursor").join("rules"),
        ] {
            let entries = match std::fs::read_dir(&dir) {
                Ok(e) => e,
                Err(_) => continue,
            };
            for entry in entries.flatten() {
                let p = entry.path();
                if !p.is_file() {
                    continue;
                }
                let rel = p
                    .strip_prefix(&self.workspace_root)
                    .map(|r| r.to_string_lossy().to_string())
                    .unwrap_or_else(|_| p.to_string_lossy().to_string());
                if out.iter().any(|(r, _)| *r == rel) {
                    continue;
                }
                let title = std::fs::read_to_string(&p)
                    .ok()
                    .and_then(|c| {
                        c.lines()
                            .find(|l| l.starts_with("# "))
                            .map(|l| l[2..].trim().to_string())
                    })
                    .unwrap_or_default();
                out.push((rel, title));
            }
        }
        out
    }

    pub fn new() -> Self {
        Self::with_initial_path(None)
    }

    pub fn with_initial_path(initial_path: Option<PathBuf>) -> Self {
        let (resolved_root, has_workspace) = resolve_workspace_root(initial_path.clone());
        let root = resolved_root.unwrap_or_default();
        let mut file_tree = Vec::new();
        if has_workspace && root.is_dir() {
            FileNode::populate_tree(&root, &mut file_tree, 1);
        }
        let recent_workspaces = Self::load_recent_workspaces();

        let restored_messages = if has_workspace && root.is_dir() {
            Self::load_persisted_kortex_messages(&root)
        } else {
            Vec::new()
        };
        let active_messages = restored_messages;

        let initial_thread = AgentThread {
            id: "thread-1".to_string(),
            title: "Chat 1".to_string(),
            created_at: "Just now".to_string(),
            messages: active_messages.clone(),
            ..Default::default()
        };

        let terminal_lines: Vec<String> = Vec::new();

        // Zero-lag startup: PTY and local AI services stay dormant until explicitly started
        let pty: Option<Arc<crate::terminal_pty::NativePtySession>> = None;
        let terminal_sessions: Vec<Arc<crate::terminal_pty::NativePtySession>> = Vec::new();

        // Model list is built from what this machine actually has: GGUFs found on
        // disk, plus one entry per cloud provider whose API key is present.
        let anthropic_api_key = Self::read_initial_api_key("anthropic", "ANTHROPIC_API_KEY");
        let openai_api_key = Self::read_initial_api_key("openai", "OPENAI_API_KEY");
        let gemini_api_key = Self::read_initial_api_key("google", "GEMINI_API_KEY");
        let deepseek_api_key = Self::read_initial_api_key("deepseek", "DEEPSEEK_API_KEY");
        let modelscope_api_key = Self::read_initial_api_key("modelscope", "MODELSCOPE_API_KEY");

        // Model list is built from what this machine actually has: GGUFs found on
        // disk across Linux, macOS, and Windows, plus keyed cloud providers.
        let local_models = Self::scan_local_gguf_models(&root);
        let default_model = local_models
            .iter()
            .find(|m| m.to_lowercase().contains("escha"))
            .or_else(|| local_models.iter().find(|m| m.to_lowercase().contains("tartarus")))
            .or_else(|| local_models.first())
            .cloned()
            .or_else(|| {
                if !anthropic_api_key.trim().is_empty() {
                    Some("Claude (Anthropic API)".to_string())
                } else if !openai_api_key.trim().is_empty() {
                    Some("GPT (OpenAI API)".to_string())
                } else if !gemini_api_key.trim().is_empty() {
                    Some("Gemini (Google AI API)".to_string())
                } else if !deepseek_api_key.trim().is_empty() {
                    Some("DeepSeek V3 (DeepSeek API)".to_string())
                } else if !modelscope_api_key.trim().is_empty() {
                    Some("Qwen (ModelScope API)".to_string())
                } else {
                    None
                }
            })
            .unwrap_or_default();
        let mut available_models = local_models;
        for (label, key) in [
            ("Claude (Anthropic API)", &anthropic_api_key),
            ("GPT (OpenAI API)", &openai_api_key),
            ("Gemini (Google AI API)", &gemini_api_key),
            ("DeepSeek V3 (DeepSeek API)", &deepseek_api_key),
            ("Qwen (ModelScope API)", &modelscope_api_key),
        ] {
            if !key.trim().is_empty() {
                available_models.push(label.to_string());
            }
        }

        let mut state = Self {
            services: None,
            theme: Theme::cursor_dark(),
            session_dir: None,
            left_sidebar_open: true,
            right_sidebar_open: true,
            iphone_preview_open: false,
            bottom_panel_open: false,
            active_activity: ActivityTab::Explorer,
            active_right_tab: RightSidebarTab::AgentChat,
            active_bottom_tab: BottomPanelTab::Terminal,
            active_emulator_subtab: EmulatorSubTab::Device,
            mobile_build: MobileBuildState::default(),
            focused_panel: FocusedPanel::Editor,
            tabs: Vec::new(),
            active_tab_idx: None,
            is_split_editor: false,
            active_pane: 0,
            secondary_tabs: Vec::new(),
            active_secondary_tab_idx: None,
            split_ratio: 0.5,
            split_horizontal: false,

            // Editor Find Bar
            find_bar_open: false,
            find_query: String::new(),
            find_match_count: 0,
            find_case_sensitive: false,
            find_regex: false,
            find_whole_word: false,
            replace_query: String::new(),
            find_replace_mode: false,

            // Steering Rules & Hooks (loaded from real workspace rule files)
            global_rules: load_global_rules(&root, has_workspace),
            agent_hooks: Vec::new(),

            // Specs & Spec-to-Code
            specs_prompt: String::new(),
            specs_projects: Vec::new(),
            active_specs_project_idx: None,

            // Kortex Services (populated from live index stats)
            kortex_chunks_indexed: 0,
            kortex_indexing_status: "Idle".to_string(),
            kortex_kv_running: false,

            // Inference Backend & Engine Runtime
            ai_inference_backend: "kortex".to_string(),
            kortex_server_running: false,
            kortex_server_pid: None,
            kortex_selected_model: default_model.clone(),
            claude_code_cli_enabled: true,
            route_messages_via: "Auto (Kortex proxy if running)".to_string(),
            openai_custom_url: "http://127.0.0.1:8000/v1".to_string(),
            inference_model_picker_open: false,
            route_dropdown_open: false,

            agent_mode: "Agent".to_string(),
            agent_model: default_model,
            available_ai_models: available_models,
            anthropic_api_key,
            openai_api_key,
            gemini_api_key,
            deepseek_api_key,
            modelscope_api_key,
            byok_models: std::collections::HashMap::new(),
            byok_models_loading: false,
            byok_models_error: String::new(),
            agent_model_provider: None,
            reasoning_active: false,
            composer_input: String::new(),
            chat_messages: active_messages,
            is_agent_thinking: false,
            ai_turn: Arc::new(Mutex::new(AiTurnState::default())),
            acp: Default::default(),
            agent_threads: vec![initial_thread],
            active_thread_idx: 0,
            chats_dirty: false,
            chats_saved_at: None,
            usage: usage_stats::UsageStats::default(),
            cua_probe: None,
            history_query: String::new(),
            automations: Vec::new(),
            automation_draft_name: String::new(),
            automation_draft_prompt: String::new(),
            automation_draft_schedule: String::from("daily 09:00"),
            automation_draft_error: None,
            automation_checked_at: None,
            show_archived_chats: false,
            update_available: None,
            update_url: None,
            whiteboard: Default::default(),
            whiteboard_color: 0xe6e7e9,
            whiteboard_width: 0.009,
            whiteboard_drawing: false,
            vphone_label: String::new(),
            vphone_pairing_draft: String::new(),
            agent_profiles: agent_profiles::builtins(),
            active_profile: String::new(),
            slash_selected: 0,
            proposals: Vec::new(),
            build_studio: crate::panels::build_studio::BuildStudioFields::default(),
            remote: crate::panels::remote::RemoteState::default(),
            trajectory_filter: String::new(),
            trajectory_failures_only: false,
            trajectory_expanded: std::collections::HashSet::new(),
            is_yolo_mode: true,
            is_continuous_mode: false,
            model_picker_open: false,
            mode_picker_open: false,
            expanded_thoughts: std::collections::HashSet::new(),
            live_thought_expanded: false,
            copied_msg_idx: None,
            chat_revealed: None,
            editing_msg_idx: None,
            edit_msg_input: String::new(),
            thinking_start_instant: None,
            has_workspace,
            workspace_root: root.clone(),
            recent_workspaces,
            file_tree,
            explorer_create: None,
            is_reloading: false,
            reloading_message: None,
            search: crate::panels::SearchState::default(),
            scm: crate::panels::ScmState::default(),
            problems: crate::panels::ProblemsState::default(),
            output: crate::panels::OutputState::default(),
            debug: crate::panels::DebugState::default(),
            test_explorer: crate::panels::TestExplorerState::default(),
            markdown_preview: crate::panels::MarkdownPreviewState::default(),
            run_configs: crate::panels::RunConfigsState::new(&root),
            ports: crate::panels::PortsState::default(),
            jobs: crate::panels::JobsState::default(),
            debug_console: crate::panels::DebugConsoleState::default(),
            logcat: crate::panels::LogcatState::default(),
            browser: crate::panels::BrowserPanelState::default(),
            vector_search: crate::panels::VectorSearchState::default(),
            mcp_store: {
                let mut m = crate::panels::McpStoreState::default();
                m.load_from_disk();
                m
            },
            outline: crate::panels::OutlineState::default(),
            keybindings: crate::panels::KeybindingsState::new(),
            canvases: load_canvases(&root),
            visual: Default::default(),
            android_avds: Vec::new(),
            android_avds_loaded: false,
            selected_avd: String::new(),
            text_capture: TextFieldCapture::None,
            workspace_trusted: true,
            workspace_trust_dismissed: false,
            pending_tool_permission: None,
            terminal_lines,
            terminal_input: String::new(),
            terminal_input_caret: 0,
            terminal_active_prompt: String::new(),
            terminal_spans: Vec::new(),
            terminal_synced_revision: 0,
            pty,
            terminal_sessions,
            active_terminal_idx: 0,
            terminal_blocks: Vec::new(),
            terminal_history: Vec::new(),
            terminal_history_idx: None,
            terminal_warp_mode: false,
            terminal_preferred_shell: if cfg!(windows) {
                if ::engine::domain::workspace::ide_shell::resolve_git_bash_exe().is_some() {
                    "bash".to_string()
                } else {
                    "powershell".to_string()
                }
            } else {
                std::env::var("SHELL")
                    .ok()
                    .map(|s| {
                        if s.contains("zsh") {
                            "zsh".to_string()
                        } else if s.contains("fish") {
                            "fish".to_string()
                        } else {
                            "bash".to_string()
                        }
                    })
                    .unwrap_or_else(|| "bash".to_string())
            },
            terminal_cwd: std::path::PathBuf::new(),
            terminal_filter_query: String::new(),
            terminal_show_filter: false,
            hades_shell: crate::terminal_sh::HadesShell::new(),
            status_message: "Ready".to_string(),

            context_menu: ContextMenuState::default(),
            toast_manager: ToastManager::default(),
            inline_edit: InlineEditState::default(),
            current_thought: None,
            inference_health: crate::ui::InferenceHealthState::default(),
            local_ai: crate::panels::local_ai::LocalAiState::default(),
            settings_category: 0,
            settings_item: 0,
            settings_search: String::new(),
            default_tab_size: 4,
            format_on_save: true,
            agent_temperature: 0.2,
            agent_reasoning_budget: 4096,
            block_outbound_network: false,
            require_plan_approval: true,
            apex_engine_models: std::collections::HashMap::new(),
            show_welcome_on_startup: default_show_welcome(),
            auto_save: AutoSaveMode::Off,
            auto_save_dirty_since_ms: None,
            inlay_hints_enabled: true,
            active_theme_name: "Cursor Dark".to_string(),
            editor_font_size: 14,
            line_numbers_enabled: true,
            telemetry_enabled: false,
            default_shell: "PowerShell".to_string(),
            agent_auto_approve_terminal: false,
            agent_auto_approve_file_write: true,
            agent_reasoning_effort: "High".to_string(),
            sidebar_width: 260.0,
            right_sidebar_width: 360.0,
            iphone_preview_width: 390.0,
            bottom_panel_height: 240.0,
            is_resizing_sidebar: false,
            is_resizing_right_sidebar: false,
            is_resizing_iphone_preview: false,
            is_resizing_bottom_panel: false,
            minimap_hover: None,

            vision_chat_enabled: false,

            hover_info: None,
            hover_row: 0,

            vsx: {
                let extensions_dir = dirs::home_dir()
                    .map(|h| h.join(".vscodium-rust").join("extensions"))
                    .unwrap_or_else(|| root.join("extensions"));
                crate::editor::vsx::manager::VsxManager::new(extensions_dir)
            },
            extensions_category: 0,
            lsp: Arc::new(Mutex::new(crate::editor::engine::lsp::LspManager::new(root.clone()))),
            ext_host: Arc::new(Mutex::new(crate::editor::engine::vsx::ext_host::ExtHostBridge::spawn(&root))),
            code_actions: crate::editor::engine::code_actions::CodeActionState::new(),
            rename: crate::editor::engine::rename::RenameState::new(),
            references: crate::editor::engine::references::ReferencesState::new(),
            sticky_scroll: crate::editor::engine::sticky_scroll::StickyScrollModel::new(),
            minimap: crate::editor::engine::minimap::MinimapModel::new(),
            bracket_pairs: crate::editor::engine::bracket_pairs::BracketPairState::default(),
            multi_cursor: crate::editor::engine::multi_cursor::MultiCursorState::default(),
        };
        state.vsx.language_services.active_ext_host = Some(state.ext_host.clone());

        // git status is refreshed asynchronously by HadesAppView::new so startup
        // never blocks the UI thread on git subprocesses.

        state.load_preferences();
        state.load_chats();
        state.load_usage();
        state.load_automations();
        state.load_whiteboard();
        state.agent_profiles =
            agent_profiles::load(&agent_profiles::profiles_path(state.session_dir.as_deref()));
        let mut opened_initial_file = false;
        if let Some(ref p) = initial_path {
            if p.is_file() {
                state.open_file(&p.to_string_lossy());
                opened_initial_file = true;
            }
        }
        if !opened_initial_file {
            let restored = state.load_session();
            if !restored && state.has_workspace && state.workspace_root.join("src-native").exists() {
                let main_rs = state.workspace_root.join("src-native").join("src").join("main.rs");
                if main_rs.exists() {
                    state.open_file(&main_rs.to_string_lossy());
                }
            }
        }
        state
    }

    pub fn workspace_display_name(&self) -> String {
        if !self.has_workspace || self.workspace_root.as_os_str().is_empty() {
            "NO FOLDER OPENED".to_string()
        } else {
            self.workspace_root
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| self.workspace_root.to_string_lossy().to_string())
        }
    }

    pub fn load_recent_workspaces() -> Vec<PathBuf> {
        if let Some(home) = dirs::home_dir() {
            let file = home.join(".vscodium-rust").join("recent_workspaces.json");
            if let Ok(data) = std::fs::read_to_string(&file) {
                if let Ok(list) = serde_json::from_str::<Vec<PathBuf>>(&data) {
                    return list.into_iter().filter(|p| p.is_dir()).collect();
                }
            }
        }
        Vec::new()
    }

    pub fn add_recent_workspace(&mut self, path: &Path) {
        let p = path.to_path_buf();
        self.recent_workspaces.retain(|existing| existing != &p);
        self.recent_workspaces.insert(0, p);
        if self.recent_workspaces.len() > 10 {
            self.recent_workspaces.truncate(10);
        }
        let dir = self
            .session_dir
            .clone()
            .unwrap_or_else(|| dirs::home_dir().map(|h| h.join(".vscodium-rust")).unwrap_or_default());
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join("recent_workspaces.json");
        if let Ok(json) = serde_json::to_string_pretty(&self.recent_workspaces) {
            let _ = std::fs::write(file, json);
        }
    }

    pub fn populate_tree(dir: &Path, out: &mut Vec<FileNode>, depth_limit: usize) {
        FileNode::populate_tree(dir, out, depth_limit);
    }

    /// Detect which cross-platform mobile framework the current workspace is,
    /// for the mobile Build panel. Cheap (reads a few manifest files).
    pub fn refresh_mobile_framework(&mut self) {
        self.mobile_build.detected = if self.has_workspace {
            ::engine::domain::mobile::frameworks::detect(&self.workspace_root).map(|p| {
                let fw = p.framework.display_name();
                match p.app_name {
                    Some(name) => format!("{fw} · {name}"),
                    None => fw.to_string(),
                }
            })
        } else {
            None
        };
    }

    pub fn refresh_file_tree(&mut self) {
        if !self.has_workspace || !self.workspace_root.is_dir() {
            self.file_tree.clear();
            return;
        }
        let root = self.workspace_root.clone();
        let mut tree = Vec::new();
        FileNode::populate_tree(&root, &mut tree, 1);
        self.file_tree = tree;
    }

    pub fn open_workspace(&mut self, path: PathBuf) {
        if path.is_dir() {
            // 1. If currently in a valid workspace, save its session state first
            if self.has_workspace && self.workspace_root.is_dir() {
                self.save_workspace_session(&self.workspace_root.clone());
            }

            self.is_reloading = true;
            let folder_name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("folder")
                .to_string();
            self.reloading_message = Some(format!("Loading workspace: {folder_name}"));

            // 2. Switch workspace root
            self.has_workspace = true;
            self.workspace_root = path.clone();
            self.add_recent_workspace(&path);
            self.refresh_file_tree();

            // Point the shared AI engine at this folder
            self.sync_engine_root(path.clone());
            // NOTE: git status is refreshed asynchronously by the HadesAppView
            // wrapper (app.rs) so the UI thread never blocks on git subprocesses
            // while opening a workspace.
            self.run_configs.reload(&path);
            self.refresh_canvases();
            self.refresh_mobile_framework();

            // Re-instantiate LSP Manager for the new workspace root
            self.lsp = Arc::new(Mutex::new(crate::editor::engine::lsp::LspManager::new(path.clone())));

            // Re-spawn VSX ExtHostBridge for the new workspace root
            self.ext_host = Arc::new(Mutex::new(crate::editor::engine::vsx::ext_host::ExtHostBridge::spawn(&path)));
            self.vsx.language_services.active_ext_host = Some(self.ext_host.clone());

            // Reset terminals for the new workspace root
            self.terminal_sessions.clear();
            self.pty = None;
            self.active_terminal_idx = 0;
            self.terminal_lines.clear();
            self.clear_terminal_blocks();
            self.spawn_terminal(None);

            // Clear search query and results
            self.search = crate::panels::SearchState::default();

            // 3. Try to restore saved workspace session
            let restored = self.load_workspace_session(&path);
            if !restored {
                self.tabs.clear();
                self.active_tab_idx = None;
                self.secondary_tabs.clear();
                self.active_secondary_tab_idx = None;
                self.is_split_editor = false;
            }

            self.toast_manager.push_info(&format!("Opened folder: {}", self.workspace_root.display()));

            // 4. Save to both per-workspace storage and active session
            self.save_session();
        }
    }

    /// Close the currently open workspace folder (VS Code File > Close Folder).
    /// Saves the leaving workspace session, resets file tree, tabs, terminal,
    /// SCM, and restores the pristine no-workspace workbench state.
    pub fn close_workspace(&mut self) {
        if self.has_workspace && self.workspace_root.is_dir() {
            self.save_workspace_session(&self.workspace_root.clone());
        }

        self.is_reloading = true;
        self.reloading_message = Some("Closing folder...".to_string());

        self.has_workspace = false;
        self.workspace_root = PathBuf::default();
        self.file_tree.clear();
        self.tabs.clear();
        self.active_tab_idx = None;
        self.secondary_tabs.clear();
        self.active_secondary_tab_idx = None;
        self.is_split_editor = false;
        self.scm.refresh(&PathBuf::default());
        self.run_configs = crate::panels::RunConfigsState::default();
        self.canvases.clear();
        self.search = crate::panels::SearchState::default();

        let home = self.workspace_or_home();
        self.lsp = Arc::new(Mutex::new(crate::editor::engine::lsp::LspManager::new(home.clone())));
        self.ext_host = Arc::new(Mutex::new(crate::editor::engine::vsx::ext_host::ExtHostBridge::spawn(&home)));
        self.vsx.language_services.active_ext_host = Some(self.ext_host.clone());

        self.terminal_sessions.clear();
        self.pty = None;
        self.active_terminal_idx = 0;
        self.terminal_lines.clear();
        self.clear_terminal_blocks();
        if home.is_dir() {
            self.spawn_terminal(None);
        }

        self.sync_engine_root(PathBuf::default());
        self.save_session();
        self.toast_manager.push_info("Folder closed");
    }

    /// Reload the current workspace state (VS Code-style reload window).
    /// Refreshes the file tree, SCM git status, launch/task configs, canvases,
    /// language services, and re-reads open files from disk.
    pub fn reload_workspace(&mut self) {
        if !self.has_workspace || !self.workspace_root.is_dir() {
            self.toast_manager.push_warning("No workspace folder is currently open to reload");
            return;
        }
        let root = self.workspace_root.clone();
        let display = self.workspace_display_name();
        self.is_reloading = true;
        self.reloading_message = Some(format!("Reloading workspace: {display}"));

        self.refresh_file_tree();
        // git status refreshed asynchronously by the app.rs wrapper (see
        // open_workspace note) to keep the UI thread responsive.
        self.run_configs.reload(&root);
        self.refresh_canvases();

        // Refresh LSP & ExtHost
        self.lsp = Arc::new(Mutex::new(crate::editor::engine::lsp::LspManager::new(root.clone())));
        self.ext_host = Arc::new(Mutex::new(crate::editor::engine::vsx::ext_host::ExtHostBridge::spawn(&root)));
        self.vsx.language_services.active_ext_host = Some(self.ext_host.clone());

        for tab in &mut self.tabs {
            let p = Path::new(&tab.path);
            if p.exists() {
                if let Ok(content) = std::fs::read_to_string(p) {
                    if !tab.dirty {
                        tab.reload_from_content(content);
                    }
                }
            }
        }
        for tab in &mut self.secondary_tabs {
            let p = Path::new(&tab.path);
            if p.exists() {
                if let Ok(content) = std::fs::read_to_string(p) {
                    if !tab.dirty {
                        tab.reload_from_content(content);
                    }
                }
            }
        }
        self.save_session();
        self.toast_manager.push_info(&format!("Reloaded workspace: {display}"));
    }

    /// Point the shared Sentient engine at `root` (folder open / session restore).
    /// Mirrors the webview `set_root_path` wiring so the native shell gets the
    /// same per-project root + `.aim` remount + conversation reset semantics.
    /// No-op when the backend hasn't been created yet — `ensure_services` syncs
    /// it on first creation.
    pub fn sync_engine_root(&mut self, root: PathBuf) {
        if let Some(svc) = self.services.as_ref() {
            let engine = svc.state.ai.engine.clone();
            engine.set_root_path(root);
        }
    }

    /// Base directory for creating new files/folders: the open workspace when
    /// present, otherwise the user's home dir. Never the CWD — creating into
    /// `PathBuf::default()` silently lands files in the app's launch directory
    /// where the explorer can't show them.
    pub fn workspace_or_home(&self) -> PathBuf {
        if self.has_workspace && self.workspace_root.is_dir() {
            self.workspace_root.clone()
        } else {
            dirs::home_dir().unwrap_or_default()
        }
    }

    pub fn create_new_file(&mut self, relative_name: &str) {
        let full_path = self.workspace_or_home().join(relative_name);
        if !full_path.exists() {
            let _ = std::fs::write(&full_path, "");
        }
        self.refresh_file_tree();
        self.open_file(&full_path.to_string_lossy());
    }

    pub fn create_new_folder(&mut self, relative_name: &str) {
        let full_path = self.workspace_or_home().join(relative_name);
        if !full_path.exists() {
            let _ = std::fs::create_dir_all(&full_path);
        }
        self.refresh_file_tree();
    }

    pub fn clear_terminal(&mut self) {
        self.terminal_lines.clear();
        self.terminal_input.clear();
        self.terminal_active_prompt.clear();
        if let Some(pty) = self.active_pty() {
            pty.clear();
        }
    }

    pub fn clear_ai_chat(&mut self) {
        self.chat_messages.clear();
    }

    pub fn set_thought(&mut self, logic: &str, action: &str, confidence: Option<f32>) {
        self.current_thought = Some(crate::ui::AiThought::new(logic, action, confidence));
    }

    pub fn clear_thought(&mut self) {
        self.current_thought = None;
    }

    pub fn toggle_inference_health(&mut self) {
        self.inference_health.toggle_visibility();
    }

    pub fn active_pty(&self) -> Option<Arc<crate::terminal_pty::NativePtySession>> {
        self.terminal_sessions
            .get(self.active_terminal_idx)
            .cloned()
            .or_else(|| self.pty.clone())
    }

    pub fn ensure_pty(&mut self) -> Option<Arc<crate::terminal_pty::NativePtySession>> {
        if self.terminal_sessions.is_empty() {
            let preferred = self.terminal_preferred_shell.clone();
            self.spawn_terminal(Some(&preferred));
        }
        if self.pty.is_none() && !self.terminal_sessions.is_empty() {
            self.pty = self.terminal_sessions.get(self.active_terminal_idx).cloned();
        }
        self.active_pty()
    }

    pub fn ensure_services(&mut self) -> &AppServices {
        if self.services.is_none() {
            let config_dir = dirs::config_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join("vscodium-rust");
            let services = AppServices::init(config_dir);
            // Engine events reach the native UI through this sink; without it
            // every `EditorState::emit` is dropped (tool permission prompts,
            // propose-edit, notifications…).
            if let Ok(mut slot) = services.state.event_sink.write() {
                *slot = Some(crate::engine_events::sink());
            }
            // Launch the enabled servers from mcp_servers.json for the agent.
            let mcp_engine = services.state.ai.engine.clone();
            ::engine::event_sink::spawn_detached(async move {
                if let Err(e) = mcp_engine.init_mcp_servers().await {
                    eprintln!("[MCP] startup failed: {e}");
                }
            });
            self.services = Some(services);
            // Point the freshly-created engine at the currently open workspace so
            // the AI root + per-project .aim memory match the folder on screen
            // from the very first prompt (lazy init — no heavy work at startup).
            if self.has_workspace && self.workspace_root.is_dir() {
                let engine = self.services.as_ref().unwrap().state.ai.engine.clone();
                engine.set_root_path(self.workspace_root.clone());
            }
        }
        self.services.as_ref().unwrap()
    }

    pub fn spawn_terminal(&mut self, shell: Option<&str>) {
        let root = self.workspace_or_home();
        let idx = self.terminal_sessions.len() + 1;
        let portable_bash = ::engine::domain::workspace::ide_shell::resolve_git_bash_exe();
        let target_shell = shell.unwrap_or(self.terminal_preferred_shell.as_str());
        let (shell_cmd, title_shell) = match target_shell {
            "bash" | "sh" => {
                if let Some(ref p) = portable_bash {
                    (p.to_string_lossy().to_string(), "bash")
                } else {
                    ("bash".to_string(), "bash")
                }
            }
            "wsl" | "wsl.exe" => ("wsl.exe".to_string(), "wsl"),
            "zsh" => ("zsh".to_string(), "zsh"),
            "fish" => ("fish".to_string(), "fish"),
            "cmd" | "cmd.exe" => ("cmd.exe".to_string(), "cmd"),
            "pwsh" | "powershell" | "powershell.exe" => {
                ("powershell.exe".to_string(), "pwsh")
            }
            custom => {
                if custom.is_empty() {
                    if cfg!(windows) {
                        if let Some(ref p) = portable_bash {
                            (p.to_string_lossy().to_string(), "bash")
                        } else {
                            ("powershell.exe".to_string(), "pwsh")
                        }
                    } else {
                        let default_sh = std::env::var("SHELL").unwrap_or_else(|_| "bash".to_string());
                        let title = if default_sh.contains("zsh") {
                            "zsh"
                        } else if default_sh.contains("fish") {
                            "fish"
                        } else {
                            "bash"
                        };
                        (default_sh, title)
                    }
                } else {
                    (custom.to_string(), "custom")
                }
            }
        };
        let title = format!("{idx}: {title_shell}");
        if let Ok(sess) =
            crate::terminal_pty::NativePtySession::spawn_with_shell(&root, &shell_cmd, &title)
        {
            let arc = Arc::new(sess);
            self.terminal_sessions.push(arc);
            self.active_terminal_idx = self.terminal_sessions.len() - 1;
            self.pty = Some(self.terminal_sessions[self.active_terminal_idx].clone());
            self.terminal_lines.clear();
        }
    }

    pub fn kill_active_terminal(&mut self) {
        let idx = self.active_terminal_idx;
        self.kill_terminal_idx(idx);
    }

    pub fn kill_terminal_idx(&mut self, idx: usize) {
        if self.terminal_sessions.len() > 1 && idx < self.terminal_sessions.len() {
            self.terminal_sessions.remove(idx);
            if self.active_terminal_idx >= self.terminal_sessions.len() {
                self.active_terminal_idx = self.terminal_sessions.len().saturating_sub(1);
            }
            self.pty = self
                .terminal_sessions
                .get(self.active_terminal_idx)
                .cloned();
            self.terminal_lines.clear();
            self.terminal_synced_revision = 0;
        } else if let Some(sess) = self.terminal_sessions.first() {
            sess.clear();
            self.terminal_lines.clear();
        }
    }

    pub fn select_terminal(&mut self, idx: usize) {
        if idx < self.terminal_sessions.len() {
            self.active_terminal_idx = idx;
            self.pty = Some(self.terminal_sessions[idx].clone());
            self.terminal_lines.clear();
            self.terminal_synced_revision = 0;
        }
    }

    // ── Conversation history ────────────────────────────────────────────────

    fn chats_path(&self) -> std::path::PathBuf {
        chat_store::history_path(self.session_dir.as_deref())
    }

    /// Restore conversations from disk. The in-memory placeholder thread is
    /// kept only when there is no history to show.
    pub fn load_chats(&mut self) {
        let threads = chat_store::load(&self.chats_path());
        if threads.is_empty() {
            return;
        }
        self.agent_threads = threads;
        // Resume the most recent live conversation; archived ones stay put.
        let idx = self
            .agent_threads
            .iter()
            .position(|t| !t.archived)
            .unwrap_or(0);
        self.active_thread_idx = idx;
        self.chat_messages = self.agent_threads[idx].messages.clone();
    }

    /// Copy the live transcript into the active thread and stamp it. Call after
    /// any change to `chat_messages`.
    pub fn sync_active_thread(&mut self) {
        let messages = self.chat_messages.clone();
        let workspace = (self.has_workspace && self.workspace_root.is_dir())
            .then(|| self.workspace_root.clone());
        if let Some(t) = self.agent_threads.get_mut(self.active_thread_idx) {
            t.messages = messages;
            t.updated_at = chat_store::now_secs();
            if t.workspace.is_none() {
                t.workspace = workspace;
            }
            t.retitle_from_first_message();
        }
        self.chats_dirty = true;
    }

    /// Write history if it changed and the last write was long enough ago.
    /// Driven by the render tick, so a streaming turn costs one write every
    /// couple of seconds instead of one per token.
    pub fn flush_chats_if_due(&mut self) {
        if !self.chats_dirty {
            return;
        }
        let due = self
            .chats_saved_at
            .map(|t| t.elapsed() >= std::time::Duration::from_secs(2))
            .unwrap_or(true);
        if due {
            self.flush_chats_now();
        }
    }

    pub fn flush_chats_now(&mut self) {
        chat_store::save(&self.chats_path(), &self.agent_threads);
        self.chats_dirty = false;
        self.chats_saved_at = Some(std::time::Instant::now());
    }

    /// Pull in every Claude Code session on this machine.
    ///
    /// Idempotent: a session already imported is refreshed in place, keeping
    /// whatever the user pinned or archived, so pressing this twice does not
    /// double the history.
    pub fn import_claude_sessions(&mut self) {
        let report = ::engine::domain::shell::claude_import::import_from_home(
            &mut self.agent_threads,
        );
        if report.imported == 0 && report.replaced == 0 {
            self.toast_manager
                .push_info("No Claude Code sessions found under ~/.claude/projects");
            return;
        }
        chat_store::sort(&mut self.agent_threads);
        self.flush_chats_now();
        let mut msg = format!("Imported {} conversation(s)", report.imported);
        if report.replaced > 0 {
            msg.push_str(&format!(", refreshed {}", report.replaced));
        }
        if report.unreadable > 0 {
            msg.push_str(&format!(", {} unreadable", report.unreadable));
        }
        self.toast_manager.push_success(&msg);
    }

    // ── Workflows ───────────────────────────────────────────────────────────

    /// Ask the agent to run a saved workflow.
    ///
    /// Named explicitly rather than described in prose: a model told to "run
    /// the review workflow" may paraphrase the steps itself instead of calling
    /// the tool, which skips the per-step record entirely.
    pub fn run_workflow(&mut self, name: &str) {
        if self.is_agent_thinking {
            self.toast_manager
                .push_warning("A turn is already running — wait for it to finish");
            return;
        }
        let prompt = format!(
            "Use the run_workflow tool with workflow=\"{name}\". Report each step's result."
        );
        if self.send_ai_prompt(&prompt) {
            self.active_right_tab = RightSidebarTab::AgentChat;
            self.toast_manager
                .push_info(&format!("Running workflow \"{name}\""));
        }
    }

    /// Recent workflow runs, newest first. Read from the same file the engine
    /// appends to after each run.
    pub fn workflow_runs(&self) -> Vec<::engine::domain::services::workflow::Run> {
        let path = ::engine::domain::services::workflow::runs_path(None);
        let mut runs = ::engine::domain::services::workflow::load_runs(&path);
        runs.reverse();
        runs
    }

    // ── Automations ─────────────────────────────────────────────────────────

    fn automations_path(&self) -> std::path::PathBuf {
        ::engine::domain::services::automation::automations_path(self.session_dir.as_deref())
    }

    pub fn load_automations(&mut self) {
        self.automations =
            ::engine::domain::services::automation::load(&self.automations_path());
    }

    pub fn save_automations(&self) {
        ::engine::domain::services::automation::save(
            &self.automations_path(),
            &self.automations,
        );
    }

    /// Add the draft as an automation. Returns the error to show inline when
    /// the schedule or the fields do not make sense — a scheduled run is not
    /// something to create from a half-filled form.
    pub fn add_automation_from_draft(&mut self) -> Result<(), String> {
        use ::engine::domain::services::automation::{Automation, Schedule};

        let name = self.automation_draft_name.trim();
        let prompt = self.automation_draft_prompt.trim();
        if name.is_empty() {
            return Err("Give it a name.".to_string());
        }
        if prompt.is_empty() {
            return Err("Say what the agent should do.".to_string());
        }
        let schedule = Schedule::parse(&self.automation_draft_schedule)?;

        let now = chat_store::now_secs();
        let mut a = Automation::new(name, prompt, schedule, now);
        // Scope to the open project when there is one: a standing instruction
        // about this repo should not run against whatever is open later.
        if self.has_workspace && self.workspace_root.is_dir() {
            a.workspace = Some(self.workspace_root.clone());
        }
        self.automations.push(a);
        self.save_automations();
        self.automation_draft_name.clear();
        self.automation_draft_prompt.clear();
        self.automation_draft_error = None;
        Ok(())
    }

    pub fn toggle_automation(&mut self, id: &str) {
        if let Some(a) = self.automations.iter_mut().find(|a| a.id == id) {
            a.enabled = !a.enabled;
            self.save_automations();
        }
    }

    pub fn remove_automation(&mut self, id: &str) {
        self.automations.retain(|a| a.id != id);
        self.save_automations();
    }

    /// Ids of automations due now, at most one per check.
    ///
    /// One at a time on purpose: they share a single local model, and firing
    /// three standing instructions at once would queue three agent loops behind
    /// each other while the user is trying to work.
    pub fn due_automation(&mut self) -> Option<String> {
        // Only worth checking a few times a minute.
        let due_for_check = self
            .automation_checked_at
            .map(|t| t.elapsed() >= std::time::Duration::from_secs(20))
            .unwrap_or(true);
        if !due_for_check || self.automations.is_empty() {
            return None;
        }
        self.automation_checked_at = Some(std::time::Instant::now());

        // Never start one on top of a turn the user is waiting for.
        if self.is_agent_thinking {
            return None;
        }

        let now = chat_store::now_secs();
        let id = ::engine::domain::services::automation::due_now(&self.automations, now)
            .first()
            .map(|a| a.id.clone())?;
        // Stamp before running: a run that crashes must not re-fire in a loop.
        if let Some(a) = self.automations.iter_mut().find(|a| a.id == id) {
            a.mark_ran(now);
        }
        self.save_automations();
        Some(id)
    }

    /// Start the due automation's run, if any. Returns its name so the caller
    /// can say what fired.
    ///
    /// Each run gets its **own** conversation: appending a scheduled run to
    /// whatever the user last had open would interleave machine-initiated work
    /// with theirs and poison that thread's context.
    pub fn run_due_automation(&mut self) -> Option<String> {
        let id = self.due_automation()?;
        let (name, prompt) = self
            .automations
            .iter()
            .find(|a| a.id == id)
            .map(|a| (a.name.clone(), a.prompt.clone()))?;

        self.create_agent_thread();
        if let Some(t) = self.agent_threads.get_mut(self.active_thread_idx) {
            t.title = format!("Automation: {name}");
        }
        if self.send_ai_prompt(&prompt) {
            self.toast_manager
                .push_info(&format!("Automation \"{name}\" started"));
            Some(name)
        } else {
            None
        }
    }

    // ── Usage tally ─────────────────────────────────────────────────────────

    fn usage_path(&self) -> std::path::PathBuf {
        usage_stats::usage_path(self.session_dir.as_deref())
    }

    pub fn load_usage(&mut self) {
        self.usage = usage_stats::load(&self.usage_path());
    }

    /// Written on each completed turn rather than per token, so this needs no
    /// debounce of its own — a turn is seconds apart at best.
    pub fn save_usage(&self) {
        usage_stats::save(&self.usage_path(), &self.usage);
    }

    pub fn reset_usage(&mut self) {
        self.usage.clear();
        self.save_usage();
    }

    /// Threads to draw, newest first, pinned on top. Scoped to the current
    /// workspace when one is open — a conversation about another project is
    /// noise here — plus anything not tagged with a workspace yet.
    pub fn visible_threads(&self) -> Vec<(usize, &AgentThread)> {
        let root = (self.has_workspace && self.workspace_root.is_dir())
            .then(|| self.workspace_root.clone());
        let mut rows: Vec<(usize, &AgentThread)> = self
            .agent_threads
            .iter()
            .enumerate()
            .filter(|(idx, t)| {
                if t.archived && !self.show_archived_chats {
                    // The active conversation stays visible even if archived,
                    // so the list can never disagree with the open transcript.
                    return *idx == self.active_thread_idx;
                }
                match (&root, &t.workspace) {
                    (Some(root), Some(ws)) => ws == root,
                    _ => true,
                }
            })
            .collect();
        rows.sort_by(|(_, a), (_, b)| {
            b.pinned.cmp(&a.pinned).then(b.updated_at.cmp(&a.updated_at))
        });
        rows
    }

    /// Write a conversation to `~/Downloads/<title>.md` (or the home dir) and
    /// report where it went.
    pub fn export_thread(&mut self, idx: usize) {
        let Some(thread) = self.agent_threads.get(idx).cloned() else {
            return;
        };
        let md = chat_store::to_markdown(&thread);
        let stem: String = thread
            .title
            .chars()
            .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
            .collect();
        let stem = stem.trim_matches('-').to_string();
        let name = if stem.is_empty() { "conversation".to_string() } else { stem };
        let dir = dirs::download_dir().or_else(dirs::home_dir).unwrap_or_else(|| PathBuf::from("."));
        let path = dir.join(format!("{name}.md"));
        match std::fs::write(&path, md) {
            Ok(()) => self
                .toast_manager
                .push_success(&format!("Exported to {}", path.display())),
            Err(e) => self.toast_manager.push_error(&format!("Export failed: {e}")),
        }
    }

    // ── Whiteboard ──────────────────────────────────────────────────────────

    fn whiteboard_path(&self) -> PathBuf {
        // Per workspace: a board belongs to the project it was drawn for.
        let dir = if self.has_workspace && self.workspace_root.is_dir() {
            self.workspace_root.join(".vscodium")
        } else {
            dirs::home_dir().unwrap_or_default().join(".vscodium-rust")
        };
        dir.join("whiteboard.json")
    }

    pub fn whiteboard_begin(&mut self, p: ::engine::domain::workspace::whiteboard::Point) {
        let (c, w) = (self.whiteboard_color, self.whiteboard_width);
        self.whiteboard.begin(c, w, p);
        self.whiteboard_drawing = true;
    }

    pub fn whiteboard_end(&mut self) {
        if !self.whiteboard_drawing {
            return;
        }
        self.whiteboard.end();
        self.whiteboard_drawing = false;
        // Save per stroke rather than per point: cheap, and a crash loses at
        // most the stroke in progress.
        let _ = self.whiteboard.save(&self.whiteboard_path());
    }

    pub fn whiteboard_undo(&mut self) {
        if self.whiteboard.undo() {
            let _ = self.whiteboard.save(&self.whiteboard_path());
        }
    }

    pub fn whiteboard_clear(&mut self) {
        self.whiteboard.clear();
        let _ = self.whiteboard.save(&self.whiteboard_path());
    }

    pub fn load_whiteboard(&mut self) {
        self.whiteboard =
            ::engine::domain::workspace::whiteboard::Board::load(&self.whiteboard_path());
    }

    // ── Agent profiles ──────────────────────────────────────────────────────

    fn profiles_path(&self) -> PathBuf {
        agent_profiles::profiles_path(self.session_dir.as_deref())
    }

    /// Apply a saved profile to the live agent settings.
    pub fn apply_agent_profile(&mut self, name: &str) {
        let Some(p) = self.agent_profiles.iter().find(|p| p.name == name).cloned() else {
            return;
        };
        self.agent_mode = p.mode.clone();
        if !p.model.is_empty() {
            self.agent_model = p.model.clone();
        }
        self.agent_temperature = p.temperature;
        self.agent_reasoning_effort = p.reasoning_effort.clone();
        self.is_yolo_mode = p.auto_approve;
        self.active_profile = p.name.clone();
        let approval = if p.auto_approve { "auto-approve ON" } else { "tools will ask" };
        self.toast_manager
            .push_info(&format!("Profile \"{}\" · {} · {approval}", p.name, p.mode));
    }

    /// Capture the current settings as a new profile.
    pub fn save_profile_from_current(&mut self, base_name: &str) {
        let name = agent_profiles::unique_name(&self.agent_profiles, base_name);
        let profile = agent_profiles::AgentProfile {
            name: name.clone(),
            model: self.agent_model.clone(),
            mode: self.agent_mode.clone(),
            temperature: self.agent_temperature,
            reasoning_effort: self.agent_reasoning_effort.clone(),
            auto_approve: self.is_yolo_mode,
            instructions: String::new(),
            builtin: false,
        };
        self.agent_profiles.push(profile);
        agent_profiles::save(&self.profiles_path(), &self.agent_profiles);
        self.active_profile = name.clone();
        self.toast_manager.push_success(&format!("Saved profile \"{name}\""));
    }

    /// Delete a user profile. Built-ins are kept — they are the floor.
    pub fn delete_agent_profile(&mut self, name: &str) {
        let Some(idx) = self.agent_profiles.iter().position(|p| p.name == name) else {
            return;
        };
        if self.agent_profiles[idx].builtin {
            self.toast_manager
                .push_warning("Built-in profiles can be edited but not deleted");
            return;
        }
        self.agent_profiles.remove(idx);
        if self.active_profile == name {
            self.active_profile.clear();
        }
        agent_profiles::save(&self.profiles_path(), &self.agent_profiles);
    }

    /// Write a portable settings bundle. Credentials are left out by the
    /// engine, so the file is safe to commit or hand to a colleague.
    pub fn export_settings_bundle(&mut self) {
        use ::engine::domain::workspace::settings_bundle as sb;
        let config_dir = dirs::home_dir()
            .map(|h| h.join(".vscodium-rust"))
            .unwrap_or_else(|| PathBuf::from("."));
        let dest = sb::default_bundle_path();
        match sb::write(&config_dir, &dest, "vscodium-rust") {
            Ok(count) => self.toast_manager.push_success(&format!(
                "Exported {count} settings file(s) to {}",
                dest.display()
            )),
            Err(e) => self.toast_manager.push_error(&format!("Export failed: {e}")),
        }
    }

    /// Apply a settings bundle, keeping a `.bak` of whatever it replaces.
    ///
    /// The picker blocks, so it runs on a worker thread; the apply is quick and
    /// happens there too, with the outcome reported through the engine log.
    pub fn import_settings_bundle(&mut self) {
        use ::engine::domain::workspace::settings_bundle as sb;
        let config_dir = dirs::home_dir()
            .map(|h| h.join(".vscodium-rust"))
            .unwrap_or_else(|| PathBuf::from("."));
        self.toast_manager
            .push_info("Choose a settings bundle — a restart applies everything");
        std::thread::spawn(move || {
            let Some(src) = rfd::FileDialog::new()
                .set_title("Import settings bundle")
                .add_filter("Settings bundle", &["json"])
                .pick_file()
            else {
                return;
            };
            let outcome = sb::read(&src).and_then(|bundle| sb::import(&config_dir, &bundle));
            // The toast manager belongs to the UI thread, so the result goes
            // through the engine event queue the tick already drains.
            crate::engine_events::notify(match outcome {
                Ok(files) => format!("Imported {} settings file(s); restart to apply", files.len()),
                Err(e) => format!("Import failed: {e}"),
            });
        });
    }

    pub fn toggle_pin_thread(&mut self, idx: usize) {
        if let Some(t) = self.agent_threads.get_mut(idx) {
            t.pinned = !t.pinned;
            self.chats_dirty = true;
            self.flush_chats_now();
        }
    }

    pub fn toggle_archive_thread(&mut self, idx: usize) {
        if let Some(t) = self.agent_threads.get_mut(idx) {
            t.archived = !t.archived;
            self.chats_dirty = true;
            self.flush_chats_now();
        }
    }

    pub fn create_agent_thread(&mut self) {
        // Save current messages to active thread before creating new one
        self.sync_active_thread();

        let count = self.agent_threads.len() + 1;
        let thread = AgentThread {
            id: format!("thread-{}", chat_store::now_secs()),
            title: format!("New Conversation {count}"),
            created_at: chrono::Local::now().format("%H:%M:%S").to_string(),
            updated_at: chat_store::now_secs(),
            workspace: (self.has_workspace && self.workspace_root.is_dir())
                .then(|| self.workspace_root.clone()),
            ..Default::default()
        };
        self.agent_threads.push(thread);
        self.active_thread_idx = self.agent_threads.len() - 1;
        self.chat_messages.clear();
        self.flush_chats_now();
    }

    pub fn select_agent_thread(&mut self, idx: usize) {
        if idx < self.agent_threads.len() {
            self.sync_active_thread();
            self.active_thread_idx = idx;
            self.chat_messages = self.agent_threads[idx].messages.clone();
            self.flush_chats_now();
        }
    }

    /// Open a thread by its id. Returns false when no thread has that id.
    ///
    /// Search results are ranked, so a hit's position says nothing about its
    /// index in `agent_threads` — selecting by position would open whichever
    /// conversation happened to sit there.
    pub fn select_agent_thread_by_id(&mut self, id: &str) -> bool {
        match self.agent_threads.iter().position(|t| t.id == id) {
            Some(idx) => {
                self.select_agent_thread(idx);
                true
            }
            None => false,
        }
    }

    /// Close thread `idx`. Keeps the transcript bookkeeping consistent:
    /// indices after a removal shift correctly, and the live `chat_messages`
    /// is re-synced when the active thread is the one being closed (so the
    /// removed thread's messages cannot bleed into another conversation).
    pub fn close_agent_thread(&mut self, idx: usize) {
        if idx >= self.agent_threads.len() {
            return;
        }
        if self.agent_threads.len() == 1 {
            // Last thread: reset it to a fresh conversation instead of deleting.
            self.agent_threads[0].messages.clear();
            self.chat_messages.clear();
            self.active_thread_idx = 0;
            self.status_message = "Chat history cleared.".to_string();
            self.flush_chats_now();
            return;
        }
        let was_active = idx == self.active_thread_idx;
        self.agent_threads.remove(idx);
        if was_active {
            if self.active_thread_idx >= self.agent_threads.len() {
                self.active_thread_idx = self.agent_threads.len() - 1;
            }
            self.chat_messages = self.agent_threads[self.active_thread_idx].messages.clone();
        } else if idx < self.active_thread_idx {
            self.active_thread_idx -= 1;
        }
        self.flush_chats_now();
    }

    pub fn sync_terminal_lines(&mut self) {
        self.apply_warp_events();
        self.sync_classic_screen();
    }

    /// Apply background command output: live snapshots, then final output and
    /// `Finish`, which marks a block done.
    fn apply_warp_events(&mut self) {
        use crate::domain::terminal::WarpEvent;
        let events = crate::terminal_pty::drain_warp_events();
        if events.is_empty() {
            return;
        }
        for ev in events {
            match ev {
                WarpEvent::Output { id, lines } => {
                    if let Some(block) = self.terminal_blocks.iter_mut().find(|b| b.id == id) {
                        block.lines = lines;
                    }
                }
                WarpEvent::Finish { id, duration_ms, exit_code } => {
                    if let Some(block) = self.terminal_blocks.iter_mut().find(|b| b.id == id) {
                        block.duration_ms = Some(duration_ms);
                        block.exit_code = Some(exit_code);
                        block.is_running = false;
                    }
                }
            }
        }
        self.trim_terminal_blocks();
    }

    /// Take the emulator's view of the screen, but only when the terminal is on
    /// screen and has changed since the last copy.
    ///
    /// The emulator owns the scrollback, so this replaces rather than appends:
    /// appending drained lines was how the same output arrived twice whenever a
    /// program redrew a line in place.
    fn sync_classic_screen(&mut self) {
        let visible = self.bottom_panel_open
            && self.active_bottom_tab == crate::domain::layout::BottomPanelTab::Terminal;
        let Some(pty) = self.active_pty().filter(|_| visible) else {
            return;
        };
        let revision = pty.revision();
        if revision == self.terminal_synced_revision {
            return;
        }
        self.terminal_synced_revision = revision;
        self.terminal_lines = pty.poll_tail(CLASSIC_VISIBLE_LINES);
        self.terminal_spans = pty.screen_spans();
        let prompt = pty.active_prompt.lock().map(|p| p.clone());
        if let Ok(prompt) = prompt {
            self.terminal_active_prompt = prompt;
        }
    }

    pub fn push_terminal_block(&mut self, block: crate::domain::terminal::TerminalBlock) {
        self.terminal_blocks.push(block);
        self.trim_terminal_blocks();
    }

    fn trim_terminal_blocks(&mut self) {
        crate::domain::terminal::cap_blocks(
            &mut self.terminal_blocks,
            crate::domain::terminal::MAX_TERMINAL_BLOCKS,
            crate::domain::terminal::MAX_TERMINAL_BLOCK_BYTES,
        );
    }

    /// Kill anything still running, then drop every block.
    pub fn clear_terminal_blocks(&mut self) {
        self.kill_all_running_blocks();
        self.terminal_blocks.clear();
    }

    /// A block's full retained output, for copy and "ask the agent" actions.
    pub fn terminal_block_output(&self, block_id: &str) -> String {
        self.terminal_blocks
            .iter()
            .find(|b| b.id == block_id)
            .map(|b| b.lines.join("\n"))
            .unwrap_or_default()
    }

    pub fn terminal_history_prev(&mut self) {
        if self.terminal_history.is_empty() {
            return;
        }
        let next_idx = match self.terminal_history_idx {
            None => self.terminal_history.len().saturating_sub(1),
            Some(0) => 0,
            Some(i) => i.saturating_sub(1),
        };
        self.terminal_history_idx = Some(next_idx);
        if let Some(cmd) = self.terminal_history.get(next_idx).cloned() {
            self.set_terminal_input(cmd);
        }
    }

    pub fn terminal_history_next(&mut self) {
        if let Some(idx) = self.terminal_history_idx {
            if idx + 1 < self.terminal_history.len() {
                let next_idx = idx + 1;
                self.terminal_history_idx = Some(next_idx);
                if let Some(cmd) = self.terminal_history.get(next_idx).cloned() {
                    self.set_terminal_input(cmd);
                }
            } else {
                self.terminal_history_idx = None;
                self.set_terminal_input(String::new());
            }
        }
    }

    pub fn toggle_terminal_block_collapse(&mut self, block_id: &str) {
        if let Some(block) = self.terminal_blocks.iter_mut().find(|b| b.id == block_id) {
            block.collapsed = !block.collapsed;
        }
    }

    pub fn remove_terminal_block(&mut self, block_id: &str) {
        if self
            .terminal_blocks
            .iter()
            .any(|b| b.id == block_id && b.is_running)
        {
            crate::terminal_pty::warp_kill(block_id);
        }
        self.terminal_blocks.retain(|b| b.id != block_id);
    }

    pub fn filter_terminal_blocks(&self) -> Vec<&crate::domain::terminal::TerminalBlock> {
        let q = self.terminal_filter_query.trim().to_lowercase();
        if q.is_empty() {
            return self.terminal_blocks.iter().collect();
        }
        self.terminal_blocks
            .iter()
            .filter(|b| b.matches_filter(&q))
            .collect()
    }

    pub fn workspace_quick_commands(&self) -> Vec<&'static str> {
        if !self.has_workspace {
            return vec!["git status", "ls -la", "pwd", "whoami"];
        }
        let root = &self.workspace_root;
        if root.join("Cargo.toml").is_file() {
            vec!["cargo check", "cargo test", "git status", "git diff", "ls -la"]
        } else if root.join("package.json").is_file() {
            vec!["npm test", "npm run dev", "git status", "git diff", "ls -la"]
        } else if root.join("pyproject.toml").is_file() || root.join("requirements.txt").is_file() {
            vec!["python -m pytest", "python main.py", "git status", "git diff", "ls -la"]
        } else if root.join("go.mod").is_file() {
            vec!["go test ./...", "go run .", "git status", "git diff", "ls -la"]
        } else {
            vec!["git status", "git diff", "git log --oneline -n 5", "ls -la"]
        }
    }

    fn active_thread_id(&self) -> &str {
        self.agent_threads
            .get(self.active_thread_idx)
            .map(|t| t.id.as_str())
            .unwrap_or_default()
    }

    fn chat_revealed_count(&self) -> usize {
        match &self.chat_revealed {
            Some((id, count)) if id.as_str() == self.active_thread_id() => *count,
            _ => 0,
        }
    }

    /// Index of the first chat message the panel draws.
    pub fn chat_window_start(&self) -> usize {
        self.chat_messages
            .len()
            .saturating_sub(CHAT_WINDOW_MESSAGES + self.chat_revealed_count())
    }

    pub fn show_earlier_messages(&mut self) {
        let count = self.chat_revealed_count() + CHAT_WINDOW_MESSAGES;
        self.chat_revealed = Some((self.active_thread_id().to_string(), count));
    }

    /// The end of the streaming answer. Only this much is copied and parsed per
    /// frame; the full buffer becomes the finished message.
    pub fn current_streaming_text(&self) -> String {
        if let Ok(t) = self.ai_turn.lock() {
            if let Ok(sc) = t.streamed_content.lock() {
                return stream_tail(&sc, STREAM_VIEW_BYTES);
            }
        }
        String::new()
    }

    pub fn current_streaming_thoughts(&self) -> String {
        if let Ok(t) = self.ai_turn.lock() {
            if let Ok(st) = t.streamed_thoughts.lock() {
                return stream_tail(&st, STREAM_VIEW_BYTES);
            }
        }
        String::new()
    }

    pub fn current_live_metrics(&self) -> (usize, f64, f64, Option<f64>) {
        if let Ok(t) = self.ai_turn.lock() {
            let tokens = t.live_tokens_count.lock().map(|c| *c).unwrap_or(0);
            let tps = t.live_tokens_per_sec.lock().map(|s| *s).unwrap_or(0.0);
            let elapsed = t.live_elapsed_secs.lock().map(|e| *e).unwrap_or(0.0);
            let mtp = t.live_mtp_rate.lock().ok().and_then(|m| *m);
            return (tokens, tps, elapsed, mtp);
        }
        (0, 0.0, 0.0, None)
    }

    pub fn start_edit_message(&mut self, idx: usize) {
        if idx < self.chat_messages.len() && self.chat_messages[idx].is_user {
            self.editing_msg_idx = Some(idx);
            self.edit_msg_input = self.chat_messages[idx].text.clone();
        }
    }

    pub fn cancel_edit_message(&mut self) {
        self.editing_msg_idx = None;
        self.edit_msg_input.clear();
    }

    pub fn save_and_resend_message(&mut self, idx: usize) {
        let new_text = self.edit_msg_input.trim().to_string();
        if new_text.is_empty() || self.is_agent_thinking {
            return;
        }
        self.cancel_edit_message();
        if idx < self.chat_messages.len() {
            self.chat_messages.truncate(idx);
        }
        self.send_ai_prompt(&new_text);
    }

    pub fn toggle_markdown_preview(&mut self) {
        self.markdown_preview.is_open = !self.markdown_preview.is_open;
    }

    pub fn trust_workspace(&mut self) {
        self.workspace_trusted = true;
        self.workspace_trust_dismissed = true;
        self.status_message = "Workspace trusted. Full features enabled.".to_string();
    }

    pub fn dismiss_workspace_trust(&mut self) {
        self.workspace_trust_dismissed = true;
    }

    /// Drain engine events and act on the ones the shell handles. Called from
    /// the render tick, so it must stay allocation-light and never block.
    pub fn poll_engine_events(&mut self) -> bool {
        let events = crate::engine_events::drain();
        if events.is_empty() {
            return false;
        }
        let mut changed = false;
        for (event, payload) in events {
            match event.as_str() {
                "tool_permission_request" => {
                    let id = payload.get("id").and_then(|v| v.as_str()).unwrap_or_default().to_string();
                    let tool = payload.get("tool").and_then(|v| v.as_str()).unwrap_or("tool").to_string();
                    let level = payload
                        .get("level")
                        .and_then(|v| v.as_str())
                        .unwrap_or("dangerous")
                        .to_string();
                    // Pretty-print so a shell command or patch is readable in
                    // the dialog rather than one long escaped line.
                    let args = payload
                        .get("args")
                        .map(|a| serde_json::to_string_pretty(a).unwrap_or_else(|_| a.to_string()))
                        .unwrap_or_default();
                    if id.is_empty() {
                        continue;
                    }
                    // Auto-approve answers immediately instead of letting the
                    // engine's 60s timeout decide.
                    if self.is_yolo_mode {
                        self.resolve_engine_permission(&id, true);
                    } else {
                        self.request_tool_permission(id, tool, args, level);
                    }
                    changed = true;
                }
                "update-available" => {
                    self.update_available = payload
                        .get("latest")
                        .and_then(|v| v.as_str())
                        .map(String::from);
                    self.update_url =
                        payload.get("url").and_then(|v| v.as_str()).map(String::from);
                    changed = true;
                }
                "user-notification" => {
                    if let Some(msg) = payload.get("message").and_then(|v| v.as_str()) {
                        self.toast_manager.push_info(msg);
                        changed = true;
                    }
                }
                // The engine emits this throughout a turn; only the terminal
                // one carries final totals, so the intermediate ones would
                // double-count.
                "inference-progress" => {
                    let complete = payload
                        .get("status")
                        .and_then(|v| v.as_str())
                        .is_some_and(|s| s == "complete");
                    if complete {
                        let tokens = payload
                            .get("total_tokens")
                            .and_then(|v| v.as_u64())
                            .unwrap_or(0);
                        let secs = payload
                            .get("elapsed_secs")
                            .and_then(|v| v.as_u64())
                            .unwrap_or(0);
                        let model = self.kortex_selected_model.clone();
                        self.usage.record_turn(&model, tokens, secs);
                        self.save_usage();
                        changed = true;
                    }
                }
                "ai-tool-call" => {
                    let model = self.kortex_selected_model.clone();
                    self.usage.record_tool_call(&model);
                    changed = true;
                }
                _ => {}
            }
        }
        changed
    }

    /// Drain the engine's proposal queue into the review list. Separate from
    /// `poll_engine_events` because the engine exposes this one as a pollable
    /// buffer rather than an event.
    pub fn poll_edit_proposals(&mut self) -> bool {
        let Some(services) = self.services.as_ref() else {
            return false;
        };
        let incoming: Vec<serde_json::Value> = {
            let Ok(mut q) = services.state.ai.engine.pending_proposals.lock() else {
                return false;
            };
            if q.is_empty() {
                return false;
            }
            std::mem::take(&mut *q)
        };
        let mut changed = false;
        for raw in incoming {
            if let Some(proposal) = crate::panels::proposals::EditProposal::from_json(&raw) {
                // A second proposal for the same file supersedes the first;
                // applying both in order would reapply stale content.
                if let Some(existing) = self.proposals.iter_mut().find(|p| p.path == proposal.path) {
                    *existing = proposal;
                } else {
                    self.proposals.push(proposal);
                }
                changed = true;
            }
        }
        if changed {
            let n = self.proposals.len();
            self.toast_manager
                .push_info(&format!("{n} edit(s) awaiting review — see Pending Edits"));
        }
        changed
    }

    /// Write a proposal to disk and reload any open tab for it.
    pub fn apply_proposal(&mut self, idx: usize) {
        if idx >= self.proposals.len() {
            return;
        }
        let proposal = self.proposals.remove(idx);
        let path = self.resolve_workspace_path(&proposal.path);
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        match std::fs::write(&path, &proposal.new_content) {
            Ok(()) => {
                self.reload_tab_from_disk(&path);
                self.toast_manager
                    .push_success(&format!("Applied edit to {}", proposal.path));
            }
            Err(e) => {
                // Put it back: a failed write must not lose the proposal.
                self.proposals.insert(idx.min(self.proposals.len()), proposal);
                self.toast_manager.push_error(&format!("Write failed: {e}"));
            }
        }
    }

    pub fn apply_all_proposals(&mut self) {
        while !self.proposals.is_empty() {
            let before = self.proposals.len();
            self.apply_proposal(0);
            // A proposal that failed to write is re-inserted; stop rather than
            // spinning on it forever.
            if self.proposals.len() >= before {
                break;
            }
        }
    }

    /// Resolve a possibly-relative proposal path against the workspace.
    pub fn resolve_workspace_path(&self, path: &str) -> PathBuf {
        let p = PathBuf::from(path);
        if p.is_absolute() {
            p
        } else {
            self.workspace_root.join(p)
        }
    }

    /// Replace an open tab's buffer with what is now on disk.
    fn reload_tab_from_disk(&mut self, path: &Path) {
        let target = path.to_string_lossy().to_string();
        let Ok(content) = std::fs::read_to_string(path) else {
            return;
        };
        let tab_size = self.default_tab_size;
        for tab in self.tabs.iter_mut().chain(self.secondary_tabs.iter_mut()) {
            if tab.path == target {
                let title = tab.title.clone();
                let pinned = tab.is_pinned;
                let mut fresh = OpenTab::new(target.clone(), title, content.clone());
                fresh.model.tab_size = tab_size;
                fresh.is_pinned = pinned;
                *tab = fresh;
            }
        }
        self.sync_lsp_for_active_tab();
    }

    /// Hand the engine its answer. The engine parks a oneshot sender per
    /// request id and blocks the tool call on it; dropping the sender without
    /// sending is what made every prompt deny after a 60s stall.
    fn resolve_engine_permission(&mut self, id: &str, allow: bool) {
        let Some(services) = self.services.as_ref() else {
            return;
        };
        let sender = services
            .state
            .services
            .tool_permissions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(id);
        if let Some(tx) = sender {
            let _ = tx.send(allow);
        }
    }

    pub fn request_tool_permission(
        &mut self,
        id: String,
        tool: String,
        args: String,
        level: String,
    ) {
        if self.is_yolo_mode {
            return;
        }
        self.pending_tool_permission = Some(ToolPermissionRequest {
            id,
            tool,
            args,
            level,
        });
    }

    pub fn respond_tool_permission(&mut self, id: &str, allow: bool) {
        self.pending_tool_permission = None;
        self.resolve_engine_permission(id, allow);
        if allow {
            self.status_message = "Tool execution permitted.".to_string();
        } else {
            self.status_message = "Tool execution denied by user.".to_string();
        }
    }

    pub fn set_ai_inference_backend(&mut self, backend: &str) {
        self.ai_inference_backend = backend.to_string();
        let name = match backend {
            "kortex" => "Kortex ROCmFPX / Vulkan Ternary (127.0.0.1:8001)",
            "lemonade" => "Lemonade Local Daemon (127.0.0.1:13305)",
            "openai" => "OpenAI-compatible API",
            _ => backend,
        };
        self.toast_manager.push_info(&format!("Inference backend: {name}"));
    }

    pub fn is_ternary_bonsai(name: &str) -> bool {
        let lower = name.to_lowercase();
        lower.contains("bonsai")
            || lower.contains("ternary")
            || lower.contains("hikari07jp")
    }

    pub fn set_kortex_model(&mut self, model: &str) {
        self.kortex_selected_model = model.to_string();
        self.agent_model = model.to_string();
        self.ai_inference_backend = "kortex".to_string();
        if Self::is_ternary_bonsai(model) {
            self.ensure_kortex_server_running();
        }
        self.inference_model_picker_open = false;
        self.toast_manager.push_info(&format!("Model selected: {model}"));
    }

    pub fn ensure_kortex_server_running(&mut self) -> bool {
        // Check if Kortex / llama-server is already alive on port 8001
        let is_up = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_millis(350))
            .build()
            .ok()
            .and_then(|c| c.get("http://127.0.0.1:8001/health").send().ok())
            .map(|r| r.status().is_success())
            .unwrap_or(false);

        if is_up {
            self.kortex_server_running = true;
            self.ai_inference_backend = "kortex".to_string();
            self.inference_health.endpoint = "http://127.0.0.1:8001".to_string();
            return true;
        }

        self.kortex_server_running = false;
        self.toggle_kortex_server();

        // Brief poll for server ready (up to 3s)
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_millis(250))
            .build()
            .ok();
        if let Some(c) = client {
            for _ in 0..12 {
                std::thread::sleep(std::time::Duration::from_millis(250));
                if c.get("http://127.0.0.1:8001/health").send().map(|r| r.status().is_success()).unwrap_or(false) {
                    self.kortex_server_running = true;
                    self.ai_inference_backend = "kortex".to_string();
                    self.inference_health.endpoint = "http://127.0.0.1:8001".to_string();
                    return true;
                }
            }
        }
        self.kortex_server_running
    }

    pub fn toggle_inference_model_picker(&mut self) {
        self.inference_model_picker_open = !self.inference_model_picker_open;
    }

    pub fn toggle_claude_code_cli(&mut self) {
        self.claude_code_cli_enabled = !self.claude_code_cli_enabled;
        let status = if self.claude_code_cli_enabled { "enabled" } else { "disabled" };
        self.toast_manager.push_info(&format!("Claude Code CLI: {status}"));
    }

    pub fn toggle_route_dropdown(&mut self) {
        self.route_dropdown_open = !self.route_dropdown_open;
    }

    pub fn set_route_messages_via(&mut self, route: &str) {
        self.route_messages_via = route.to_string();
        self.route_dropdown_open = false;
        self.toast_manager.push_info(&format!("Route: {route}"));
    }

    pub fn toggle_kortex_server(&mut self) {
        if self.kortex_server_running {
            if let Some(pid) = self.kortex_server_pid.take() {
                #[cfg(windows)]
                {
                    let _ = std::process::Command::new("taskkill")
                        .args(["/F", "/PID", &pid.to_string()])
                        .output();
                }
                #[cfg(not(windows))]
                {
                    let _ = std::process::Command::new("kill")
                        .args(["-9", &pid.to_string()])
                        .output();
                }
            } else {
                #[cfg(windows)]
                {
                    let _ = std::process::Command::new("taskkill")
                        .args(["/F", "/IM", "llama-server.exe"])
                        .output();
                }
            }
            self.kortex_server_running = false;
            self.toast_manager.push_info("Kortex engine stopped.");
        } else {
            let mut search_roots = Vec::new();

            // 1. Current executable directory and parent hierarchy (critical for installed app)
            if let Ok(exe) = std::env::current_exe() {
                let mut curr = exe.parent();
                for _ in 0..5 {
                    if let Some(dir) = curr {
                        search_roots.push(dir.to_path_buf());
                        curr = dir.parent();
                    } else {
                        break;
                    }
                }
            }

            // 2. Workspace root (if open)
            if self.has_workspace && self.workspace_root.is_dir() {
                search_roots.push(self.workspace_root.clone());
            }

            // 3. Current working directory
            if let Ok(cwd) = std::env::current_dir() {
                search_roots.push(cwd);
            }

            // 4. Local installation path
            if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
                search_roots.push(PathBuf::from(local_app).join("VSCodium Rust"));
            }

            // Selected model, else the first GGUF this machine actually has.
            // Never invent a name: an empty selection with no local file is a
            // hard error reported to the user, not a silent substitution.
            let raw_model = if !self.kortex_selected_model.is_empty() {
                self.kortex_selected_model.clone()
            } else if !self.agent_model.is_empty() {
                self.agent_model.clone()
            } else {
                self.available_ai_models
                    .iter()
                    .find(|m| m.to_lowercase().ends_with(".gguf"))
                    .cloned()
                    .unwrap_or_default()
            };
            if raw_model.is_empty() {
                self.toast_manager
                    .push_error("No model selected and no local GGUF found. Add a .gguf to kortex/ or pick a model in Settings.");
                return;
            }
            if !std::path::Path::new(&raw_model).is_file()
                && !self.available_ai_models.iter().any(|m| m == &raw_model)
            {
                // Keep the selection, but say plainly that it is not on disk.
                self.toast_manager.push_warning(&format!(
                    "'{raw_model}' is not a local file; Kortex will look for it in kortex/ and models/."
                ));
            }
            let model_name = Self::resolve_ai_model_id(&raw_model);
            let is_bonsai = Self::is_ternary_bonsai(&raw_model) || Self::is_ternary_bonsai(&model_name);

            // ── Resolve model file ──────────────────────────────────────────
            let mut resolved_model_path = None;

            // 0. Primary resolution via locate_local_model_file
            if let Some(p) = self.locate_local_model_file(&raw_model) {
                if p.is_file() {
                    resolved_model_path = Some(p);
                } else if p.is_dir() {
                    if let Ok(entries) = std::fs::read_dir(&p) {
                        for entry in entries.flatten() {
                            let ep = entry.path();
                            if ep.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("gguf")) {
                                resolved_model_path = Some(ep);
                                break;
                            }
                        }
                    }
                }
            }
            if resolved_model_path.is_none() {
                if let Some(p) = self.locate_local_model_file(&model_name) {
                    if p.is_file() {
                        resolved_model_path = Some(p);
                    } else if p.is_dir() {
                        if let Ok(entries) = std::fs::read_dir(&p) {
                            for entry in entries.flatten() {
                                let ep = entry.path();
                                if ep.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("gguf")) {
                                    resolved_model_path = Some(ep);
                                    break;
                                }
                            }
                        }
                    }
                }
            }

            // Dedicated resolution for Tartarus Reflex model
            if resolved_model_path.is_none() && (raw_model.to_lowercase().contains("tartarus") || model_name.to_lowercase().contains("tartarus")) {
                for root in &search_roots {
                    for cand in [
                        root.join("models").join("tartarus_0.5b_reflex_merged-Q8_0.gguf"),
                        root.join("training").join("output").join("tartarus_0.5b_reflex_merged").join("tartarus_0.5b_reflex_merged-Q8_0.gguf"),
                        root.join("training").join("output").join("tartarus_0.5b_reflex_merged-Q8_0.gguf"),
                        root.join("kortex").join("tartarus_0.5b_reflex_merged-Q8_0.gguf"),
                        root.join("tartarus_0.5b_reflex_merged-Q8_0.gguf"),
                    ] {
                        if cand.is_file() {
                            resolved_model_path = Some(cand);
                            break;
                        }
                    }
                    if resolved_model_path.is_some() { break; }
                }
            }

            if resolved_model_path.is_none() {
                let mut hub_dirs = Vec::new();
                if let Ok(user_profile) = std::env::var("USERPROFILE") {
                    hub_dirs.push(PathBuf::from(&user_profile).join(".cache").join("huggingface").join("hub"));
                }
                if let Ok(home) = std::env::var("HOME") {
                    hub_dirs.push(PathBuf::from(&home).join(".cache").join("huggingface").join("hub"));
                }
                if let Some(h) = dirs::home_dir() {
                    let p = h.join(".cache").join("huggingface").join("hub");
                    if !hub_dirs.contains(&p) {
                        hub_dirs.push(p);
                    }
                }

                for hf_hub in &hub_dirs {
                    if !hf_hub.is_dir() { continue; }

                    // Check Hikari07jp Ternary Bonsai snapshots specifically
                    if is_bonsai {
                        let bonsai_repo = hf_hub.join("models--Hikari07jp--Ternary-Bonsai-27B-Abliterated-LowDeg-GGUF");
                        if bonsai_repo.is_dir() {
                            // Check .lemonade_registry.json for snapshot_id
                            let reg_path = bonsai_repo.join(".lemonade_registry.json");
                            if let Ok(contents) = std::fs::read_to_string(&reg_path) {
                                if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&contents) {
                                    if let Some(snap_id) = parsed.get("snapshot_id").and_then(|v| v.as_str()) {
                                        let cand = bonsai_repo.join("snapshots").join(snap_id).join("Ternary-Bonsai-27B-Abliterated-LowDeg-Q2_0.gguf");
                                        if cand.is_file() {
                                            resolved_model_path = Some(cand);
                                            break;
                                        }
                                    }
                                }
                            }

                            // Check all snapshot dirs in this repo
                            let snaps_dir = bonsai_repo.join("snapshots");
                            if snaps_dir.is_dir() {
                                if let Ok(snaps) = std::fs::read_dir(&snaps_dir) {
                                    for snap in snaps.flatten() {
                                        if snap.path().is_dir() {
                                            let cand = snap.path().join("Ternary-Bonsai-27B-Abliterated-LowDeg-Q2_0.gguf");
                                            if cand.is_file() {
                                                resolved_model_path = Some(cand);
                                                break;
                                            }
                                            if let Ok(entries) = std::fs::read_dir(snap.path()) {
                                                for file in entries.flatten() {
                                                    let p = file.path();
                                                    if p.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("gguf")) {
                                                        resolved_model_path = Some(p);
                                                        break;
                                                    }
                                                }
                                            }
                                            if resolved_model_path.is_some() { break; }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if resolved_model_path.is_some() { break; }

                    // General hub scan
                    if let Ok(repos) = std::fs::read_dir(hf_hub) {
                        for repo in repos.flatten() {
                            let repo_name = repo.file_name().to_string_lossy().to_lowercase();
                            let repo_is_bonsai = is_bonsai && (repo_name.contains("bonsai") || repo_name.contains("hikari"));
                            let snap_dir = repo.path().join("snapshots");
                            if snap_dir.is_dir() {
                                if let Ok(snaps) = std::fs::read_dir(&snap_dir) {
                                    for snap in snaps.flatten() {
                                        if repo_is_bonsai {
                                            let cand = snap.path().join("Ternary-Bonsai-27B-Abliterated-LowDeg-Q2_0.gguf");
                                            if cand.is_file() {
                                                resolved_model_path = Some(cand);
                                                break;
                                            }
                                        }
                                        let cand = snap.path().join(&model_name);
                                        if cand.is_file() {
                                            resolved_model_path = Some(cand);
                                            break;
                                        }
                                        if let Ok(files) = std::fs::read_dir(snap.path()) {
                                            for f in files.flatten() {
                                                let fn_str = f.file_name().to_string_lossy().to_string();
                                                if fn_str.eq_ignore_ascii_case(&model_name)
                                                    || (is_bonsai && fn_str.to_lowercase().contains("bonsai") && fn_str.to_lowercase().ends_with(".gguf"))
                                                {
                                                    resolved_model_path = Some(f.path());
                                                    break;
                                                }
                                            }
                                        }
                                        if resolved_model_path.is_some() { break; }
                                    }
                                }
                            }
                            if resolved_model_path.is_some() { break; }
                        }
                    }
                    if resolved_model_path.is_some() { break; }
                }
            }

            // Also check search roots for local models
            if resolved_model_path.is_none() {
                for root in &search_roots {
                    let mut cands = vec![
                        root.join("kortex").join(&model_name),
                        root.join("models").join(&model_name),
                        root.join(&model_name),
                    ];
                    if is_bonsai {
                        cands.push(root.join("models").join("Ternary-Bonsai-27B-Abliterated-LowDeg-Q2_0.gguf"));
                        cands.push(root.join("kortex").join("Ternary-Bonsai-27B-Abliterated-LowDeg-Q2_0.gguf"));
                        cands.push(root.join("Ternary-Bonsai-27B-Abliterated-LowDeg-Q2_0.gguf"));
                    }
                    for c in &cands {
                        if c.is_file() {
                            resolved_model_path = Some(c.clone());
                            break;
                        }
                    }
                    if resolved_model_path.is_some() { break; }
                }
            }

            // ── Resolve Kortex / Prism llama-server binary ──────────────────
            let mut resolved_bin = None;
            for root in &search_roots {
                let candidates = [
                    root.join("kortex").join("prism-b9596").join("llama-server.exe"),
                    root.join("kortex").join("prism-vulkan-win").join("llama-server.exe"),
                    root.join("kortex").join("ROCmFPX").join("build-gfx1200-win").join("bin").join("llama-server.exe"),
                    root.join("binaries").join("rocmfpx").join("llama-server.exe"),
                    root.join("release-bundle").join("kortex").join("prism-b9596").join("llama-server.exe"),
                    root.join("release-bundle").join("binaries").join("rocmfpx").join("llama-server.exe"),
                    root.join("binaries").join("kortex").join("llama-server.exe"),
                    root.join("llama-server.exe"),
                ];
                for bin in &candidates {
                    if bin.is_file() {
                        resolved_bin = Some(bin.clone());
                        break;
                    }
                }
                if resolved_bin.is_some() { break; }
            }

            // ── Validate and Launch ─────────────────────────────────────────
            let Some(bin) = resolved_bin else {
                self.toast_manager.push_error("Cannot locate Kortex llama-server.exe in installation or workspace.");
                return;
            };

            let Some(model_file) = resolved_model_path else {
                self.toast_manager.push_error(&format!("Cannot locate model file for '{model_name}'."));
                return;
            };

            let mut cmd = std::process::Command::new(&bin);
            if let Some(parent) = bin.parent() {
                cmd.current_dir(parent);
            }
            let mut launch_args = vec![
                "-m".to_string(),
                model_file.to_string_lossy().to_string(),
                "-ngl".to_string(),
                "99".to_string(),
                "--port".to_string(),
                "8001".to_string(),
                "--host".to_string(),
                "127.0.0.1".to_string(),
                "-c".to_string(),
                if is_bonsai { "16384".to_string() } else { "32768".to_string() },
            ];
            if is_bonsai {
                launch_args.push("-fit".to_string());
                launch_args.push("off".to_string());
            }
            launch_args.push("--repeat-penalty".to_string());
            launch_args.push("1.15".to_string());
            launch_args.push("--presence-penalty".to_string());
            launch_args.push("0.2".to_string());
            cmd.args(&launch_args);
            cmd.stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x08000000);
            }
            match cmd.spawn() {
                Ok(child) => {
                    self.kortex_server_pid = Some(child.id());
                    self.kortex_server_running = true;
                    self.ai_inference_backend = "kortex".to_string();
                    self.inference_health.endpoint = "http://127.0.0.1:8001".to_string();
                    self.toast_manager.push_info(&format!("Kortex active on :8001 · {}", model_name));
                }
                Err(e) => {
                    self.toast_manager.push_error(&format!("Failed to start Kortex: {e}"));
                }
            }
        }
    }

    pub fn poll_ai_turn(&mut self) {
        // Both locks are released before touching `self`, so persisting the
        // finished turn cannot borrow `self` while a guard is still alive.
        let mut finished = None;
        let mut running = self.is_agent_thinking;
        if let Ok(t) = self.ai_turn.try_lock() {
            running = t.is_running;
            if let Ok(mut fin) = t.finished_turn.try_lock() {
                finished = fin.take();
            }
        }
        self.is_agent_thinking = running;
        if let Some(mut msg) = finished {
            if let Some(start) = self.thinking_start_instant.take() {
                msg.thought_duration_ms = Some(start.elapsed().as_millis() as u64);
            }
            self.chat_messages.push(msg);
            self.is_agent_thinking = false;
            self.sync_active_thread();
        }
    }

    pub fn toggle_model_picker(&mut self) {
        self.model_picker_open = !self.model_picker_open;
        if self.model_picker_open {
            self.mode_picker_open = false;
        }
    }

    pub fn toggle_mode_picker(&mut self) {
        self.mode_picker_open = !self.mode_picker_open;
        if self.mode_picker_open {
            self.model_picker_open = false;
        }
    }

    pub fn set_agent_model(&mut self, model: &str) {
        // Local/legacy picker selection: no explicit provider — routing falls
        // back to name-pattern matching (and then to the local backend).
        self.agent_model_provider = None;
        self.agent_model = model.to_string();
        if model.to_lowercase().contains("tartarus") {
            self.kortex_selected_model = "tartarus_0.5b_reflex_merged-Q8_0.gguf".to_string();
            if self.ai_inference_backend != "lemonade" {
                self.ai_inference_backend = "kortex".to_string();
                self.ensure_kortex_server_running();
            }
        } else if model.to_lowercase().contains("escha") {
            self.kortex_selected_model = "Qwen3.6-35B-A3B-Escha-W2-ROCmFP2.gguf".to_string();
            if self.ai_inference_backend != "lemonade" {
                self.ai_inference_backend = "kortex".to_string();
                self.ensure_kortex_server_running();
            }
        } else if Self::is_ternary_bonsai(model) {
            self.kortex_selected_model = "Ternary-Bonsai-27B-Abliterated-LowDeg-Q2_0.gguf".to_string();
            if self.ai_inference_backend != "lemonade" {
                self.ai_inference_backend = "kortex".to_string();
                self.ensure_kortex_server_running();
            }
        } else if model.to_lowercase().ends_with(".gguf") {
            self.kortex_selected_model = model.to_string();
            if self.ai_inference_backend != "lemonade" {
                self.ai_inference_backend = "kortex".to_string();
                self.ensure_kortex_server_running();
            }
        }
        self.inference_health.select_model(model);
        self.model_picker_open = false;
        self.toast_manager.push_info(&format!("Model switched: {model}"));
    }

    /// Select a model picked from a provider's LIVE listing. The id came
    /// straight from the provider's /models endpoint, so it is used verbatim
    /// (never rewritten by the local display-name table) and the provider is
    /// recorded explicitly — requests route to that cloud, not to local.
    pub fn set_cloud_agent_model(&mut self, model: &str, provider: &str) {
        self.agent_model = model.to_string();
        self.agent_model_provider = Some(provider.to_string());
        self.inference_health.select_model(model);
        self.model_picker_open = false;
        self.toast_manager
            .push_success(&format!("Model switched: {model} via {provider}"));
    }

    /// BYOK providers with a key stored, in stable display order.
    pub fn keyed_cloud_providers(&self) -> Vec<(&'static str, &'static str)> {
        let all = [
            ("anthropic", "Anthropic"),
            ("openai", "OpenAI"),
            ("google", "Google Gemini"),
            ("deepseek", "DeepSeek"),
            ("modelscope", "ModelScope"),
        ];
        all.into_iter()
            .filter(|(id, _)| match *id {
                "anthropic" => !self.anthropic_api_key.is_empty(),
                "openai" => !self.openai_api_key.is_empty(),
                "google" => !self.gemini_api_key.is_empty(),
                "deepseek" => !self.deepseek_api_key.is_empty(),
                "modelscope" => !self.modelscope_api_key.is_empty(),
                _ => false,
            })
            .collect()
    }

    pub fn set_agent_mode(&mut self, mode: &str) {
        self.agent_mode = mode.to_string();
        self.mode_picker_open = false;
        self.toast_manager.push_info(&format!("Mode switched: {mode}"));
    }

    pub fn toggle_message_thoughts(&mut self, idx: usize) {
        if self.expanded_thoughts.contains(&idx) {
            self.expanded_thoughts.remove(&idx);
        } else {
            self.expanded_thoughts.insert(idx);
        }
    }

    pub fn toggle_live_thought(&mut self) {
        self.live_thought_expanded = !self.live_thought_expanded;
    }

    pub fn cancel_ai_turn(&mut self) {
        self.acp.cancel();
        if let Ok(mut t) = self.ai_turn.lock() {
            t.is_running = false;
        }
        self.is_agent_thinking = false;
        self.status_message = "AI generation cancelled.".to_string();
    }

    pub fn clear_chat(&mut self) {
        self.chat_messages.clear();
        self.status_message = "Chat history cleared.".to_string();
    }

    pub fn set_activity(&mut self, tab: ActivityTab) {
        if tab == ActivityTab::Settings {
            self.open_settings_tab();
            return;
        }
        if self.active_activity == tab {
            self.left_sidebar_open = !self.left_sidebar_open;
        } else {
            self.active_activity = tab;
            self.left_sidebar_open = true;
        }
        self.save_session();
    }

    pub fn toggle_left_sidebar(&mut self) {
        self.left_sidebar_open = !self.left_sidebar_open;
        self.save_session();
    }

    pub fn toggle_right_sidebar(&mut self) {
        self.right_sidebar_open = !self.right_sidebar_open;
        self.save_session();
    }

    pub fn toggle_iphone_preview(&mut self) {
        self.iphone_preview_open = !self.iphone_preview_open;
        if self.iphone_preview_open {
            let udid = std::env::var("IPHONE_UDID").unwrap_or_else(|_| "auto".to_string());
            crate::panels::daemon_supervisor::start_auto_daemon_supervisor(udid);
        }
        self.save_session();
    }

    pub fn toggle_dual_sidebar(&mut self) {
        // If either is closed, open both. If both are open, close both.
        if self.right_sidebar_open && self.iphone_preview_open {
            self.right_sidebar_open = false;
            self.iphone_preview_open = false;
        } else {
            self.right_sidebar_open = true;
            self.iphone_preview_open = true;
            let udid = std::env::var("IPHONE_UDID").unwrap_or_else(|_| "auto".to_string());
            crate::panels::daemon_supervisor::start_auto_daemon_supervisor(udid);
        }
        self.save_session();
    }

    pub fn toggle_vision_chat(&mut self) {
        self.vision_chat_enabled = !self.vision_chat_enabled;
        self.save_session();
    }

    pub fn toggle_bottom_panel(&mut self) {
        self.bottom_panel_open = !self.bottom_panel_open;
        self.save_session();
    }

    pub fn resize_sidebar(&mut self, delta: f32) {
        self.sidebar_width = (self.sidebar_width + delta).clamp(160.0, 600.0);
    }

    pub fn resize_right_sidebar(&mut self, delta: f32) {
        self.right_sidebar_width = (self.right_sidebar_width + delta).clamp(220.0, 700.0);
    }

    pub fn resize_bottom_panel(&mut self, delta: f32) {
        self.bottom_panel_height = (self.bottom_panel_height + delta).clamp(100.0, 600.0);
    }

    pub fn set_bottom_tab(&mut self, tab: BottomPanelTab) {
        self.active_bottom_tab = tab;
        self.bottom_panel_open = true;
    }

    /// Stream log lines into the native multi-channel output panel
    pub fn log_output(&mut self, channel: &str, line: impl Into<String>) {
        self.output.log(channel, line);
    }

    pub fn open_file(&mut self, path: &str) {
        let p = Path::new(path);
        let resolved = if p.is_absolute() {
            p.to_path_buf()
        } else if self.has_workspace {
            self.workspace_root.join(p)
        } else {
            p.to_path_buf()
        };
        let resolved_str = resolved.to_string_lossy().to_string();

        if let Some(idx) = self
            .tabs
            .iter()
            .position(|t| t.path == resolved_str || t.path == path)
        {
            self.active_tab_idx = Some(idx);
            self.sync_lsp_for_active_tab();
            self.save_session();
            return;
        }

        let title = resolved
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();

        if crate::panels::visual::is_mermaid_file(&resolved_str) && self.open_mermaid_file(&resolved) {
            return;
        }

        // Images and Office containers are not text; opening one used to fail
        // with "stream did not contain valid UTF-8" and no preview at all.
        let kind = doc_preview::classify(&resolved);
        if kind != doc_preview::PreviewKind::Text {
            self.open_preview_tab(&resolved, resolved_str, title, kind);
            return;
        }

        match std::fs::read_to_string(&resolved) {
            Ok(content) => {
                let mut tab = OpenTab::new(resolved_str, title, content);
                tab.model.tab_size = self.default_tab_size;
                self.tabs.push(tab);
                self.active_tab_idx = Some(self.tabs.len() - 1);
                self.sync_lsp_for_active_tab();
                self.save_session();
            }
            Err(e) => {
                // An unknown extension can still be binary; sniff before
                // reporting a UTF-8 error the user cannot act on.
                let head = std::fs::File::open(&resolved)
                    .ok()
                    .and_then(|mut f| {
                        use std::io::Read;
                        let mut buf = vec![0u8; 512];
                        f.read(&mut buf).ok().map(|n| {
                            buf.truncate(n);
                            buf
                        })
                    })
                    .unwrap_or_default();
                let sniffed = doc_preview::classify_bytes(&head);
                if sniffed != doc_preview::PreviewKind::Text {
                    self.open_preview_tab(&resolved, resolved_str, title, sniffed);
                } else {
                    self.toast_manager
                        .push_error(&format!("Cannot open {}: {}", path, e));
                }
            }
        }
    }

    /// Open a tab for a file the text editor cannot hold: decode an image,
    /// extract an Office container's text, or explain why neither is possible.
    fn open_preview_tab(
        &mut self,
        resolved: &Path,
        resolved_str: String,
        title: String,
        kind: doc_preview::PreviewKind,
    ) {
        use doc_preview::PreviewKind;

        let (content, preview) = match kind {
            PreviewKind::Image => match decode_image_file(resolved) {
                Ok((img, w, h)) => (
                    format!("{title} — {w}×{h}"),
                    Some(TabPreview::Image(img, w, h)),
                ),
                Err(e) => (
                    format!("{title}\n\nCould not decode this image: {e}"),
                    Some(TabPreview::Unviewable { note: e }),
                ),
            },
            PreviewKind::Office(office) => {
                match std::fs::read(resolved)
                    .map_err(|e| e.to_string())
                    .and_then(|bytes| doc_preview::extract_office_text(&bytes, office))
                {
                    Ok(text) => (text, Some(TabPreview::Document { kind: office.label().to_string() })),
                    Err(e) => (
                        format!("{title}\n\n{} could not be read: {e}", office.label()),
                        Some(TabPreview::Unviewable { note: e }),
                    ),
                }
            }
            PreviewKind::External(label) => {
                let note = format!("{label} files open in your system viewer.");
                (
                    format!("{title}\n\n{note}"),
                    Some(TabPreview::Unviewable { note }),
                )
            }
            PreviewKind::Binary | PreviewKind::Text => {
                let size = std::fs::metadata(resolved).map(|m| m.len()).unwrap_or(0);
                let note = format!("Binary file · {size} bytes");
                (
                    format!("{title}\n\n{note}"),
                    Some(TabPreview::Unviewable { note }),
                )
            }
        };

        let mut tab = OpenTab::new(resolved_str, title, content);
        tab.model.tab_size = self.default_tab_size;
        tab.markdown_reader_mode = false;
        tab.preview = preview;
        self.tabs.push(tab);
        self.active_tab_idx = Some(self.tabs.len() - 1);
        self.save_session();
    }

    pub fn open_settings_tab(&mut self) {
        if let Some(idx) = self
            .tabs
            .iter()
            .position(|t| t.is_settings || t.path == "hades://settings")
        {
            self.active_tab_idx = Some(idx);
            self.save_session();
            return;
        }
        let tab = OpenTab::new_settings();
        self.tabs.push(tab);
        self.active_tab_idx = Some(self.tabs.len() - 1);
        self.save_session();
    }

    pub fn open_canvas(&mut self, id: &str) {
        let Some(canvas) = self.canvases.iter().find(|c| c.id == id) else {
            self.toast_manager
                .push_error(&format!("Canvas '{id}' not found"));
            return;
        };
        let path = format!("canvas://{id}");
        if let Some(idx) = self.tabs.iter().position(|t| t.path == path) {
            self.active_tab_idx = Some(idx);
            self.save_session();
            return;
        }
        let title = canvas.title.clone();
        let tab = OpenTab::new(path, title, spec_to_json(canvas));
        self.tabs.push(tab);
        self.active_tab_idx = Some(self.tabs.len() - 1);
        self.save_session();
    }

    pub fn refresh_canvases(&mut self) {
        self.canvases = load_canvases(&self.workspace_root);
    }

    pub fn select_tab(&mut self, idx: usize) {
        if idx < self.tabs.len() {
            self.active_tab_idx = Some(idx);
            self.sync_lsp_for_active_tab();
            self.save_session();
        }
    }

    pub fn close_tab(&mut self, idx: usize) {
        if idx < self.tabs.len() {
            self.tabs.remove(idx);
            if self.tabs.is_empty() {
                self.active_tab_idx = None;
            } else if let Some(cur) = self.active_tab_idx {
                if cur >= self.tabs.len() {
                    self.active_tab_idx = Some(self.tabs.len() - 1);
                }
            }
            self.sync_lsp_for_active_tab();
            self.save_session();
        }
    }

    /// Synchronize active LSP client and notify didOpen for active tab
    pub fn sync_lsp_for_active_tab(&mut self) {
        let (lang, path, content) = match self.active_tab() {
            Some(tab) => {
                if tab.model.language == "plaintext" || tab.model.language.is_empty() {
                    self.vsx.language_services.active_lsp = None;
                    return;
                }
                (
                    tab.model.language.clone(),
                    PathBuf::from(&tab.path),
                    tab.lines.join("\n"),
                )
            }
            None => {
                self.vsx.language_services.active_lsp = None;
                return;
            }
        };

        if lang == "plaintext" || content.len() > 1_000_000 {
            self.vsx.language_services.active_lsp = None;
            return;
        }

        if let Ok(mut mgr) = self.lsp.lock() {
            if let Some(client) = mgr.ensure_client(&lang) {
                let _ = client.did_open(&path, &lang, &content);
                self.vsx.language_services.active_lsp = Some(client);
            } else {
                self.vsx.language_services.active_lsp = None;
            }
        }

        if let Ok(bridge) = self.ext_host.lock() {
            bridge.document_opened(&path, &lang, &content);
        }
    }

    /// Push edits to the language server once typing pauses, then pull its
    /// diagnostics. Called from the UI tick; returns true if the active tab's
    /// diagnostics changed (so the caller can repaint). The text copy and the
    /// socket write happen on a worker thread: a 1 MB buffer is not something
    /// to serialise on the UI thread four times a second.
    pub fn sync_lsp_changes(&mut self) -> bool {
        const DEBOUNCE: std::time::Duration = std::time::Duration::from_millis(300);
        let Some(client) = self.vsx.language_services.active_lsp.clone() else {
            return false;
        };
        let Some(tab) = self.active_tab_mut() else {
            return false;
        };
        if tab.lsp_dirty_at.is_some_and(|t| t.elapsed() >= DEBOUNCE) {
            tab.lsp_dirty_at = None;
            let path = PathBuf::from(&tab.path);
            let text = tab.lines.join("\n");
            let c = client.clone();
            std::thread::spawn(move || {
                let _ = c.did_change(&path, &text);
                // Pull-only servers (current rust-analyzer) never push after an edit.
                let _ = c.pull_diagnostics(&path);
            });
        } else if client.take_refresh_request() {
            let path = PathBuf::from(&tab.path);
            let c = client.clone();
            std::thread::spawn(move || {
                let _ = c.pull_diagnostics(&path);
            });
        }
        let path = PathBuf::from(&tab.path);
        let diags = self.vsx.language_services.get_diagnostics(&path);
        match self.active_tab_mut() {
            Some(tab) if tab.model.diagnostics != diags => {
                tab.model.diagnostics = diags;
                true
            }
            _ => false,
        }
    }

    /// Pull latest diagnostics from LSP and language registry into active tab model
    pub fn refresh_active_tab_diagnostics(&mut self) {
        let path = match self.active_tab() {
            Some(tab) => PathBuf::from(&tab.path),
            None => return,
        };
        let diags = self.vsx.language_services.get_diagnostics(&path);
        if let Some(tab) = self.active_tab_mut() {
            tab.model.diagnostics = diags;
        }
    }

    /// Format document for active tab using LSP formatting or native toolchain
    pub fn format_active_tab(&mut self) -> bool {
        let (path, content, tab_size) = match self.active_tab() {
            Some(t) => (PathBuf::from(&t.path), t.lines.join("\n"), t.model.tab_size),
            None => return false,
        };

        if let Some(edits) = self
            .vsx
            .language_services
            .format_document(&path, &content, tab_size, true)
        {
            if !edits.is_empty() {
                if let Some(t) = self.active_tab_mut() {
                    t.model.apply_text_edits(&edits);
                    t.lines = t.model.buffer.lines().to_vec();
                    t.refresh_line_tokens();
                    t.dirty = true;
                    self.status_message = format!("Formatted {}", t.title);
                    return true;
                }
            }
        }
        false
    }

    /// Query and open Code Actions / Quick Fixes menu for the active cursor/selection
    pub fn trigger_code_actions_for_active_tab(&mut self) {
        let (path, row, col) = match self.active_tab() {
            Some(t) => (PathBuf::from(&t.path), t.cursor_row, t.cursor_col),
            None => return,
        };

        let actions = self
            .vsx
            .language_services
            .get_code_actions(&path, row, 0, row, col.max(1));
        if !actions.is_empty() {
            self.code_actions.open(actions, row, col);
        } else {
            self.status_message = "No code actions available".to_string();
        }
    }

    /// Apply the currently selected Code Action
    pub fn apply_selected_code_action(&mut self) -> bool {
        let action = match self.code_actions.selected_action() {
            Some(a) => a.clone(),
            None => return false,
        };

        let mut applied = false;
        if let Some(ws_edit) = action.edit {
            for (path, edits) in ws_edit.changes {
                for tab in &mut self.tabs {
                    if tab.path == path {
                        tab.model.apply_text_edits(&edits);
                        tab.lines = tab.model.buffer.lines().to_vec();
                        tab.refresh_line_tokens();
                        tab.dirty = true;
                        applied = true;
                    }
                }
            }
        }

        self.code_actions.close();
        if applied {
            self.status_message = format!("Applied: {}", action.title);
        }
        applied
    }

    /// Trigger rename symbol session for the word under the cursor
    pub fn trigger_rename_for_active_tab(&mut self) {
        let (path, row, col, word) = match self.active_tab_mut() {
            Some(t) => {
                let w = t.model.current_word_at_cursor();
                (PathBuf::from(&t.path), t.cursor_row, t.cursor_col, w)
            }
            None => return,
        };

        if word.is_empty() {
            self.status_message = "No symbol at cursor to rename".to_string();
            return;
        }

        self.rename.open(word, row, col, path);
    }

    /// Commit rename symbol across workspace
    pub fn commit_rename(&mut self) -> bool {
        if !self.rename.has_changed() {
            self.rename.close();
            return false;
        }

        let path = self.rename.file_path.clone();
        let row = self.rename.row;
        let col = self.rename.col;
        let new_name = self.rename.new_name.clone();

        let ws_edit = self
            .vsx
            .language_services
            .rename_symbol(&path, row, col, &new_name);
        self.rename.close();

        if let Some(edit) = ws_edit {
            let mut edit_count = 0;
            for (edit_path, edits) in edit.changes {
                for tab in &mut self.tabs {
                    if tab.path == edit_path {
                        tab.model.apply_text_edits(&edits);
                        tab.lines = tab.model.buffer.lines().to_vec();
                        tab.refresh_line_tokens();
                        tab.dirty = true;
                        edit_count += edits.len();
                    }
                }
            }
            self.status_message =
                format!("Renamed symbol to '{}' ({} edits)", new_name, edit_count);
            true
        } else {
            self.status_message = "Rename failed: LSP returned no edits".to_string();
            false
        }
    }

    /// Build the inputs for a references query (lines, path, symbol, row, col)
    /// from the active tab, without performing the blocking LSP call. The
    /// HadesAppView wrapper runs the query off the UI thread.
    pub fn references_query_for_active_tab(
        &mut self,
    ) -> Option<(Vec<String>, PathBuf, String, usize, usize)> {
        let t = self.active_tab_mut()?;
        let word = t.model.current_word_at_cursor();
        Some((
            t.lines.clone(),
            PathBuf::from(&t.path),
            word,
            t.cursor_row,
            t.cursor_col,
        ))
    }

    /// Query all references to symbol under cursor and open references peek panel
    pub fn find_references_for_active_tab(&mut self) {
        let (lines, path, row, col, word) = match self.active_tab_mut() {
            Some(t) => {
                let w = t.model.current_word_at_cursor();
                (
                    t.lines.clone(),
                    PathBuf::from(&t.path),
                    t.cursor_row,
                    t.cursor_col,
                    w,
                )
            }
            None => return,
        };

        if word.is_empty() {
            self.status_message = "No symbol at cursor for references".to_string();
            return;
        }

        let refs = self
            .vsx
            .language_services
            .find_references(&lines, &path, row, col);
        if !refs.is_empty() {
            let count = refs.len();
            self.references.open(word.clone(), refs, row, col);
            self.status_message = format!("Found {} reference(s) for '{}'", count, word);
        } else {
            self.status_message = format!("No references found for '{}'", word);
        }
    }

    pub fn toggle_folder(&mut self, path: &str) {
        FileNode::toggle_in_nodes(&mut self.file_tree, path);
    }

    pub fn active_tab(&self) -> Option<&OpenTab> {
        if self.is_split_editor && self.active_pane == 1 {
            if let Some(i) = self.active_secondary_tab_idx {
                return self.secondary_tabs.get(i);
            }
        }
        self.active_tab_idx.and_then(|i| self.tabs.get(i))
    }

    pub fn active_tab_mut(&mut self) -> Option<&mut OpenTab> {
        if self.is_split_editor && self.active_pane == 1 {
            if let Some(i) = self.active_secondary_tab_idx {
                return self.secondary_tabs.get_mut(i);
            }
        }
        self.active_tab_idx.and_then(|i| self.tabs.get_mut(i))
    }

    pub fn split_editor(&mut self) {
        if !self.is_split_editor {
            self.is_split_editor = true;
            self.active_pane = 1;
            if let Some(cur_tab) = self.tabs.get(self.active_tab_idx.unwrap_or(0)).cloned() {
                self.secondary_tabs = vec![cur_tab];
                self.active_secondary_tab_idx = Some(0);
            }
        } else {
            self.split_horizontal = !self.split_horizontal;
        }
        self.sync_lsp_for_active_tab();
        self.save_session();
    }

    pub fn close_split_editor(&mut self) {
        self.is_split_editor = false;
        self.active_pane = 0;
        self.secondary_tabs.clear();
        self.active_secondary_tab_idx = None;
        self.sync_lsp_for_active_tab();
        self.save_session();
    }

    pub fn focus_pane(&mut self, pane: usize) {
        self.active_pane = pane;
        self.sync_lsp_for_active_tab();
    }

    pub fn select_secondary_tab(&mut self, idx: usize) {
        if idx < self.secondary_tabs.len() {
            self.active_secondary_tab_idx = Some(idx);
            self.active_pane = 1;
            self.sync_lsp_for_active_tab();
            self.save_session();
        }
    }

    pub fn close_secondary_tab(&mut self, idx: usize) {
        if idx < self.secondary_tabs.len() {
            self.secondary_tabs.remove(idx);
            if self.secondary_tabs.is_empty() {
                self.active_secondary_tab_idx = None;
                self.is_split_editor = false;
                self.active_pane = 0;
            } else if let Some(cur) = self.active_secondary_tab_idx {
                if cur >= self.secondary_tabs.len() {
                    self.active_secondary_tab_idx = Some(self.secondary_tabs.len() - 1);
                }
            }
            self.sync_lsp_for_active_tab();
            self.save_session();
        }
    }

    pub fn toggle_sticky_scroll(&mut self) {
        self.sticky_scroll.enabled = !self.sticky_scroll.enabled;
        self.save_preferences();
    }

    pub fn toggle_minimap(&mut self) -> bool {
        let res = self.minimap.toggle();
        self.save_preferences();
        res
    }

    pub fn toggle_inlay_hints(&mut self) -> bool {
        self.inlay_hints_enabled = !self.inlay_hints_enabled;
        self.save_preferences();
        self.inlay_hints_enabled
    }

    pub fn set_tab_size(&mut self, size: usize) {
        self.default_tab_size = size;
        for tab in &mut self.tabs {
            tab.model.tab_size = size;
        }
        for tab in &mut self.secondary_tabs {
            tab.model.tab_size = size;
        }
        self.save_preferences();
    }

    pub fn toggle_word_wrap(&mut self) -> bool {
        let mut new_state = true;
        if let Some(tab) = self.active_tab_mut() {
            new_state = tab.model.toggle_word_wrap();
        }
        for tab in &mut self.tabs {
            tab.model.wrap.enabled = new_state;
            if new_state {
                tab.model.wrap.wrap_width = 100;
            }
            tab.model.wrap.recompute(tab.model.buffer.lines());
        }
        for tab in &mut self.secondary_tabs {
            tab.model.wrap.enabled = new_state;
            if new_state {
                tab.model.wrap.wrap_width = 100;
            }
            tab.model.wrap.recompute(tab.model.buffer.lines());
        }
        self.save_preferences();
        new_state
    }

    pub fn toggle_welcome_on_startup(&mut self) -> bool {
        self.show_welcome_on_startup = !self.show_welcome_on_startup;
        self.save_preferences();
        self.show_welcome_on_startup
    }

    pub fn save_preferences(&self) {
        if let Some(home) = dirs::home_dir() {
            let dir = home.join(".vscodium-rust");
            let _ = std::fs::create_dir_all(&dir);
            let prefs = EditorPreferences {
                tab_size: self.default_tab_size,
                word_wrap: self
                    .active_tab()
                    .map(|t| t.model.wrap.enabled)
                    .unwrap_or(true),
                build_bridge_url: self.build_studio.bridge_url.clone(),
                minimap: self.minimap.enabled,
                bracket_pairs: self.bracket_pairs.colorization_enabled,
                indent_guides: self.bracket_pairs.indent_guides.enabled,
                sticky_scroll: self.sticky_scroll.enabled,
                format_on_save: self.format_on_save,
                inlay_hints: self.inlay_hints_enabled,
                theme: self.active_theme_name.clone(),
                font_size: self.editor_font_size,
                line_numbers: self.line_numbers_enabled,
                telemetry: self.telemetry_enabled,
                default_shell: self.default_shell.clone(),
                auto_approve_terminal: self.agent_auto_approve_terminal,
                auto_approve_file_write: self.agent_auto_approve_file_write,
                reasoning_effort: self.agent_reasoning_effort.clone(),
                auto_save: self.auto_save,
                agent_temperature: self.agent_temperature,
                agent_reasoning_budget: self.agent_reasoning_budget,
                block_outbound_network: self.block_outbound_network,
                require_plan_approval: self.require_plan_approval,
                apex_engine_models: self.apex_engine_models.clone(),
                show_welcome_on_startup: self.show_welcome_on_startup,
            };
            if let Ok(json) = serde_json::to_string_pretty(&prefs) {
                let _ = std::fs::write(dir.join("settings.json"), json);
            }
        }
    }

    pub fn set_theme(&mut self, theme_name: &str) {
        self.active_theme_name = theme_name.to_string();
        self.theme = match theme_name {
            "Tokyo Night" => crate::theme::Theme::tokyo_night(),
            "Obsidian" => crate::theme::Theme::obsidian(),
            _ => crate::theme::Theme::cursor_dark(),
        };
        self.save_preferences();
    }

    pub fn load_preferences(&mut self) {
        if let Some(home) = dirs::home_dir() {
            let file = home.join(".vscodium-rust").join("settings.json");
            if let Ok(content) = std::fs::read_to_string(file) {
                if let Ok(prefs) = serde_json::from_str::<EditorPreferences>(&content) {
                    self.default_tab_size = prefs.tab_size;
                    self.minimap.enabled = prefs.minimap;
                    self.bracket_pairs.colorization_enabled = prefs.bracket_pairs;
                    self.bracket_pairs.indent_guides.enabled = prefs.indent_guides;
                    self.sticky_scroll.enabled = prefs.sticky_scroll;
                    self.format_on_save = prefs.format_on_save;
                    self.inlay_hints_enabled = prefs.inlay_hints;
                    self.active_theme_name = prefs.theme.clone();
                    self.theme = match self.active_theme_name.as_str() {
                        "Tokyo Night" => crate::theme::Theme::tokyo_night(),
                        "Obsidian" => crate::theme::Theme::obsidian(),
                        _ => crate::theme::Theme::cursor_dark(),
                    };
                    self.editor_font_size = prefs.font_size;
                    self.line_numbers_enabled = prefs.line_numbers;
                    self.telemetry_enabled = prefs.telemetry;
                    self.default_shell = prefs.default_shell.clone();
                    self.agent_auto_approve_terminal = prefs.auto_approve_terminal;
                    self.agent_auto_approve_file_write = prefs.auto_approve_file_write;
                    self.agent_reasoning_effort = prefs.reasoning_effort.clone();
                    self.auto_save = prefs.auto_save;
                    self.agent_temperature = prefs.agent_temperature;
                    self.agent_reasoning_budget = prefs.agent_reasoning_budget;
                    self.block_outbound_network = prefs.block_outbound_network;
                    self.require_plan_approval = prefs.require_plan_approval;
                    self.apex_engine_models = prefs.apex_engine_models;
                    self.show_welcome_on_startup = prefs.show_welcome_on_startup;
                    if !prefs.build_bridge_url.is_empty() {
                        self.build_studio.bridge_url = prefs.build_bridge_url.clone();
                    }
                    for tab in &mut self.tabs {
                        tab.model.tab_size = prefs.tab_size;
                        tab.model.wrap.enabled = prefs.word_wrap;
                        if prefs.word_wrap {
                            tab.model.wrap.wrap_width = 100;
                        }
                        tab.model.wrap.recompute(tab.model.buffer.lines());
                    }
                    for tab in &mut self.secondary_tabs {
                        tab.model.tab_size = prefs.tab_size;
                        tab.model.wrap.enabled = prefs.word_wrap;
                        if prefs.word_wrap {
                            tab.model.wrap.wrap_width = 100;
                        }
                        tab.model.wrap.recompute(tab.model.buffer.lines());
                    }
                }
            }
        }
    }

    /// Generates a deterministic workspace identifier using FNV-1a 64-bit hashing.
    /// Incorporates normalized case-insensitive path string and folder name slug.
    pub fn workspace_id(workspace: &Path) -> String {
        let norm = workspace
            .canonicalize()
            .unwrap_or_else(|_| workspace.to_path_buf());
        let norm_str = norm.to_string_lossy();
        let key = if cfg!(windows) {
            norm_str.to_lowercase().replace('/', "\\")
        } else {
            norm_str.to_string()
        };

        let mut hash: u64 = 0xcbf29ce484222325;
        for &byte in key.as_bytes() {
            hash ^= byte as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }

        let folder_name = workspace
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "workspace".to_string());
        let slug: String = folder_name
            .chars()
            .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
            .collect();
        format!("{}_{:016x}", if slug.is_empty() { "ws" } else { &slug }, hash)
    }

    /// Dedicated session file location for a specific workspace.
    pub fn workspace_session_file(&self, workspace: &Path) -> PathBuf {
        let dir = self
            .session_dir
            .clone()
            .unwrap_or_else(|| dirs::home_dir().map(|h| h.join(".vscodium-rust")).unwrap_or_default());
        let ws_id = Self::workspace_id(workspace);
        dir.join("workspaces").join(ws_id).join("session.json")
    }

    /// Save state specifically for a workspace folder.
    pub fn save_workspace_session(&self, workspace: &Path) {
        let file = self.workspace_session_file(workspace);
        self.save_session_to(&file);
    }

    /// Load state specifically for a workspace folder.
    pub fn load_workspace_session(&mut self, workspace: &Path) -> bool {
        let file = self.workspace_session_file(workspace);
        if file.exists() {
            self.load_session_from(&file)
        } else {
            false
        }
    }

    pub fn save_session(&self) {
        let dir = self
            .session_dir
            .clone()
            .unwrap_or_else(|| dirs::home_dir().map(|h| h.join(".vscodium-rust")).unwrap_or_default());
        let _ = std::fs::create_dir_all(&dir);
        self.save_session_to(&dir.join("session.json"));
        if self.has_workspace && self.workspace_root.is_dir() {
            self.save_workspace_session(&self.workspace_root);
        }
    }

    pub fn save_session_to(&self, file: &Path) {
        if let Some(parent) = file.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let session = WorkspaceSession {
            open_tabs: self
                .tabs
                .iter()
                .map(|t| OpenTabSession {
                    path: t.path.clone(),
                    cursor_row: t.cursor_row,
                    cursor_col: t.cursor_col,
                    scroll_row: t.scroll_row,
                    is_pinned: t.is_pinned,
                })
                .collect(),
            active_tab_idx: self.active_tab_idx,
            workspace_root: if self.has_workspace && self.workspace_root.is_dir() {
                Some(self.workspace_root.clone())
            } else {
                None
            },
            secondary_open_tabs: self
                .secondary_tabs
                .iter()
                .map(|t| OpenTabSession {
                    path: t.path.clone(),
                    cursor_row: t.cursor_row,
                    cursor_col: t.cursor_col,
                    scroll_row: t.scroll_row,
                    is_pinned: t.is_pinned,
                })
                .collect(),
            secondary_active_tab_idx: self.active_secondary_tab_idx,
            is_split_editor: self.is_split_editor,
            split_horizontal: self.split_horizontal,
            left_sidebar_open: self.left_sidebar_open,
            right_sidebar_open: self.right_sidebar_open,
            iphone_preview_open: self.iphone_preview_open,
            bottom_panel_open: self.bottom_panel_open,
            sidebar_width: self.sidebar_width,
            right_sidebar_width: self.right_sidebar_width,
            iphone_preview_width: self.iphone_preview_width,
            bottom_panel_height: self.bottom_panel_height,
            vision_chat_enabled: self.vision_chat_enabled,
            active_activity: self.active_activity,
            active_right_tab: self.active_right_tab,
            active_bottom_tab: self.active_bottom_tab,
        };
        if let Ok(json) = serde_json::to_string_pretty(&session) {
            let _ = std::fs::write(file, json);
        }
    }

    pub fn load_session(&mut self) -> bool {
        let dir = self
            .session_dir
            .clone()
            .unwrap_or_else(|| dirs::home_dir().map(|h| h.join(".vscodium-rust")).unwrap_or_default());
        let global_file = dir.join("session.json");
        if let Ok(content) = std::fs::read_to_string(&global_file) {
            if let Ok(session) = serde_json::from_str::<WorkspaceSession>(&content) {
                if let Some(ref ws) = session.workspace_root {
                    if ws.is_dir() {
                        let ws_file = self.workspace_session_file(ws);
                        if ws_file.exists() && self.load_session_from(&ws_file) {
                            return true;
                        }
                    }
                }
            }
        }
        self.load_session_from(&global_file)
    }

    pub fn load_session_from(&mut self, file: &Path) -> bool {
        if let Ok(content) = std::fs::read_to_string(file) {
            if let Ok(session) = serde_json::from_str::<WorkspaceSession>(&content) {
                if let Some(ref ws) = session.workspace_root {
                    if ws.is_dir() {
                        self.workspace_root = ws.clone();
                        self.has_workspace = true;
                        self.refresh_file_tree();
                        self.sync_engine_root(ws.clone());
                    }
                }
                let mut restored_tabs = Vec::new();
                for tab_sess in session.open_tabs {
                    let p = Path::new(&tab_sess.path);
                    let resolved = if p.is_absolute() {
                        p.to_path_buf()
                    } else if self.has_workspace {
                        self.workspace_root.join(p)
                    } else {
                        p.to_path_buf()
                    };
                    if resolved.exists() {
                        if let Ok(content) = std::fs::read_to_string(&resolved) {
                            let title = resolved
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .to_string();
                            let mut tab = OpenTab::new(
                                resolved.to_string_lossy().to_string(),
                                title,
                                content,
                            );
                            tab.model.tab_size = self.default_tab_size;
                            tab.cursor_row = tab_sess.cursor_row;
                            tab.cursor_col = tab_sess.cursor_col;
                            tab.scroll_row = tab_sess.scroll_row;
                            tab.is_pinned = tab_sess.is_pinned;
                            tab.model
                                .set_cursor(tab_sess.cursor_row, tab_sess.cursor_col);
                            restored_tabs.push(tab);
                        }
                    }
                }

                let mut restored_sec = Vec::new();
                for tab_sess in session.secondary_open_tabs {
                    let p = Path::new(&tab_sess.path);
                    let resolved = if p.is_absolute() {
                        p.to_path_buf()
                    } else {
                        self.workspace_root.join(p)
                    };
                    if resolved.exists() {
                        if let Ok(content) = std::fs::read_to_string(&resolved) {
                            let title = resolved
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .to_string();
                            let mut tab = OpenTab::new(
                                resolved.to_string_lossy().to_string(),
                                title,
                                content,
                            );
                            tab.model.tab_size = self.default_tab_size;
                            tab.cursor_row = tab_sess.cursor_row;
                            tab.cursor_col = tab_sess.cursor_col;
                            tab.scroll_row = tab_sess.scroll_row;
                            tab.is_pinned = tab_sess.is_pinned;
                            tab.model
                                .set_cursor(tab_sess.cursor_row, tab_sess.cursor_col);
                            restored_sec.push(tab);
                        }
                    }
                }

                self.tabs = restored_tabs;
                self.active_tab_idx = if self.tabs.is_empty() {
                    None
                } else if let Some(idx) = session.active_tab_idx {
                    if idx < self.tabs.len() {
                        Some(idx)
                    } else {
                        Some(0)
                    }
                } else {
                    Some(0)
                };

                if !restored_sec.is_empty() {
                    self.secondary_tabs = restored_sec;
                    self.is_split_editor = session.is_split_editor;
                    self.split_horizontal = session.split_horizontal;
                    if let Some(idx) = session.secondary_active_tab_idx {
                        if idx < self.secondary_tabs.len() {
                            self.active_secondary_tab_idx = Some(idx);
                        } else {
                            self.active_secondary_tab_idx = Some(0);
                        }
                    } else {
                        self.active_secondary_tab_idx = Some(0);
                    }
                } else {
                    self.secondary_tabs.clear();
                    self.is_split_editor = false;
                    self.split_horizontal = false;
                    self.active_secondary_tab_idx = None;
                }


                self.left_sidebar_open = session.left_sidebar_open;
                self.right_sidebar_open = session.right_sidebar_open;
                self.iphone_preview_open = session.iphone_preview_open;
                self.bottom_panel_open = session.bottom_panel_open;
                self.sidebar_width = session.sidebar_width;
                self.right_sidebar_width = session.right_sidebar_width.max(360.0);
                self.iphone_preview_width = session.iphone_preview_width.max(320.0);
                self.bottom_panel_height = session.bottom_panel_height;
                self.vision_chat_enabled = session.vision_chat_enabled;
                self.active_activity = if session.active_activity == ActivityTab::Settings {
                    ActivityTab::Explorer
                } else {
                    session.active_activity
                };
                self.active_right_tab = session.active_right_tab;
                self.active_bottom_tab = session.active_bottom_tab;

                self.sync_lsp_for_active_tab();
                return true;
            }
        }
        false
    }

    pub fn pin_tab(&mut self, idx: usize) {
        if let Some(tab) = self.tabs.get_mut(idx) {
            tab.is_pinned = true;
            self.save_session();
        }
    }

    pub fn unpin_tab(&mut self, idx: usize) {
        if let Some(tab) = self.tabs.get_mut(idx) {
            tab.is_pinned = false;
            self.save_session();
        }
    }

    pub fn toggle_pin_tab(&mut self, idx: usize) {
        if let Some(tab) = self.tabs.get_mut(idx) {
            tab.is_pinned = !tab.is_pinned;
            self.save_session();
        }
    }

    pub fn toggle_active_markdown_reader_mode(&mut self) {
        if let Some(tab) = self.active_tab_mut() {
            tab.markdown_reader_mode = !tab.markdown_reader_mode;
        }
    }

    pub fn add_cursor_above(&mut self) {
        if let Some(tab) = self.active_tab_mut() {
            tab.add_cursor_above();
            let count = tab.model.cursors.all_selections().len();
            self.status_message = format!("Multi-Cursor: {} selections", count);
        }
    }

    pub fn add_cursor_below(&mut self) {
        if let Some(tab) = self.active_tab_mut() {
            tab.add_cursor_below();
            let count = tab.model.cursors.all_selections().len();
            self.status_message = format!("Multi-Cursor: {} selections", count);
        }
    }

    pub fn add_next_occurrence(&mut self) -> bool {
        if let Some(tab) = self.active_tab_mut() {
            let res = tab.add_next_occurrence();
            if res {
                let count = tab.model.cursors.all_selections().len();
                self.status_message = format!("Multi-Cursor: {} selections", count);
            }
            res
        } else {
            false
        }
    }

    pub fn select_all_occurrences(&mut self) -> usize {
        if let Some(tab) = self.active_tab_mut() {
            let count = tab.select_all_occurrences();
            if count > 0 {
                self.status_message = format!("Selected all {} occurrences", count);
            }
            count
        } else {
            0
        }
    }

    /// Text currently selected in the active tab, if any.
    pub fn selected_text(&mut self) -> Option<String> {
        self.active_tab_mut().and_then(|t| t.selected_text())
    }

    /// Delete the active tab's selection, returning the removed text.
    pub fn cut_selection(&mut self) -> Option<String> {
        self.active_tab_mut().and_then(|t| t.cut_selection())
    }

    pub fn select_all(&mut self) {
        if let Some(tab) = self.active_tab_mut() {
            tab.select_all();
        }
    }

    pub fn cursor_undo(&mut self) -> bool {
        if let Some(tab) = self.active_tab_mut() {
            let res = tab.cursor_undo();
            if res {
                let count = tab.model.cursors.all_selections().len();
                self.status_message = format!("Multi-Cursor: {} selections", count);
            }
            res
        } else {
            false
        }
    }

    pub fn toggle_word_highlight(&mut self) -> bool {
        let res = self.multi_cursor.toggle_highlights();
        self.status_message = format!(
            "Word Occurrence Highlights: {}",
            if res { "On" } else { "Off" }
        );
        res
    }

    pub fn execute_terminal_command(&mut self, cmd: &str) {
        let trimmed = cmd.trim();
        if trimmed.is_empty() {
            return;
        }

        if self.terminal_history.last().map(|s| s.as_str()) != Some(trimmed) {
            self.terminal_history.push(trimmed.to_string());
            // Bound recent-command recall so a 24/7 session can't grow it forever.
            if self.terminal_history.len() > 1000 {
                let excess = self.terminal_history.len() - 1000;
                self.terminal_history.drain(0..excess);
            }
        }
        self.terminal_history_idx = None;

        if trimmed == "clear" || trimmed == "cls" {
            self.clear_terminal();
            self.clear_terminal_blocks();
            self.set_terminal_input(String::new());
            return;
        }

        let now = chrono::Local::now().format("%H:%M:%S").to_string();
        let block_id = format!("block-{}", chrono::Local::now().timestamp_nanos_opt().unwrap_or(0));
        let current_branch = if self.scm.branch.is_empty() {
            None
        } else {
            Some(self.scm.branch.clone())
        };

        if self.terminal_warp_mode {
            let command_str = trimmed.to_string();
            let cwd = self.term_cwd();

            // Tier 1: Pure-Rust in-process GNU utilities (<0.1ms execution, 0 external processes)
            if crate::terminal_sh::HadesShell::is_builtin(&command_str) {
                if let Some(res) = self.hades_shell.execute_builtin(&command_str, &cwd) {
                    // A `cd` moves only the terminal, not the whole IDE workspace.
                    if let Some(new_cwd) = res.new_cwd {
                        self.terminal_cwd = new_cwd;
                    }
                    let lines = crate::domain::terminal::cap_output(
                        res.stdout.into_iter().chain(
                            res.stderr.into_iter().map(|err| format!("\x1b[31m{}\x1b[0m", err)),
                        ),
                    );
                    let new_block = crate::domain::terminal::TerminalBlock {
                        id: block_id.clone(),
                        command: command_str,
                        cwd: self.term_cwd(),
                        branch: current_branch,
                        timestamp: now,
                        duration_ms: Some(1),
                        exit_code: Some(res.exit_code),
                        is_running: false,
                        lines,
                        collapsed: false,
                    };
                    self.push_terminal_block(new_block);
                    self.active_bottom_tab = crate::domain::layout::BottomPanelTab::Terminal;
                    self.bottom_panel_open = true;
                    self.focused_panel = crate::domain::layout::FocusedPanel::Terminal;
                    self.set_terminal_input(String::new());
                    return;
                }
            }

            let new_block = crate::domain::terminal::TerminalBlock {
                id: block_id.clone(),
                command: command_str.clone(),
                cwd: cwd.clone(),
                branch: current_branch,
                timestamp: now,
                duration_ms: None,
                exit_code: None,
                is_running: true,
                lines: Vec::new(),
                collapsed: false,
            };
            self.push_terminal_block(new_block);

            // Each block runs under its own PTY, so it is a real TTY: colour,
            // progress bars, live streaming, interactive stdin and Ctrl-C all
            // work. Output streams back through WARP_EVENT_QUEUE.
            let (exec_path, exec_args) = crate::terminal_sh::HadesShell::translate_external(
                &command_str,
                &self.terminal_preferred_shell,
                &cwd,
            );
            crate::terminal_pty::run_warp_block(block_id.clone(), exec_path, exec_args, cwd);
        } else {
            if self.active_pty().is_none() {
                self.ensure_pty();
            }
            if let Some(pty) = self.active_pty() {
                let _ = pty.send_line(trimmed);
            }
        }

        self.active_bottom_tab = crate::domain::layout::BottomPanelTab::Terminal;
        self.bottom_panel_open = true;
        self.focused_panel = crate::domain::layout::FocusedPanel::Terminal;
        self.set_terminal_input(String::new());
    }

    pub fn write_terminal_char(&mut self, ch: char) {
        let mut b = [0u8; 4];
        self.terminal_insert(ch.encode_utf8(&mut b));
    }

    pub fn delete_terminal_char(&mut self) {
        self.terminal_backspace();
    }

    pub fn submit_terminal_input(&mut self) {
        let input = std::mem::take(&mut self.terminal_input);
        self.terminal_input_caret = 0;
        self.execute_terminal_command(&input);
    }

    // ── Warp prompt line editing (caret-aware) ──────────────────────────────

    /// The working directory Warp commands run in: the terminal's own cwd once a
    /// `cd` has moved it to a real directory, otherwise the IDE workspace root.
    pub fn term_cwd(&self) -> std::path::PathBuf {
        if !self.terminal_cwd.as_os_str().is_empty() && self.terminal_cwd.is_dir() {
            self.terminal_cwd.clone()
        } else {
            self.workspace_root.clone()
        }
    }

    /// Replace the whole prompt line and park the caret at the end. Used by
    /// history recall, suggestions and quick-command pills.
    pub fn set_terminal_input(&mut self, s: String) {
        self.terminal_input = s;
        self.terminal_input_caret = self.terminal_input.len();
    }

    fn clamp_caret(&mut self) {
        if self.terminal_input_caret > self.terminal_input.len() {
            self.terminal_input_caret = self.terminal_input.len();
        }
        while self.terminal_input_caret > 0
            && !self.terminal_input.is_char_boundary(self.terminal_input_caret)
        {
            self.terminal_input_caret -= 1;
        }
    }

    pub fn terminal_insert(&mut self, text: &str) {
        self.clamp_caret();
        let at = self.terminal_input_caret;
        self.terminal_input.insert_str(at, text);
        self.terminal_input_caret = at + text.len();
    }

    pub fn terminal_backspace(&mut self) {
        self.clamp_caret();
        if self.terminal_input_caret == 0 {
            return;
        }
        let mut prev = self.terminal_input_caret - 1;
        while prev > 0 && !self.terminal_input.is_char_boundary(prev) {
            prev -= 1;
        }
        self.terminal_input.replace_range(prev..self.terminal_input_caret, "");
        self.terminal_input_caret = prev;
    }

    pub fn terminal_delete(&mut self) {
        self.clamp_caret();
        let at = self.terminal_input_caret;
        if at >= self.terminal_input.len() {
            return;
        }
        let mut next = at + 1;
        while next < self.terminal_input.len() && !self.terminal_input.is_char_boundary(next) {
            next += 1;
        }
        self.terminal_input.replace_range(at..next, "");
    }

    pub fn terminal_caret_left(&mut self) {
        self.clamp_caret();
        if self.terminal_input_caret == 0 {
            return;
        }
        let mut prev = self.terminal_input_caret - 1;
        while prev > 0 && !self.terminal_input.is_char_boundary(prev) {
            prev -= 1;
        }
        self.terminal_input_caret = prev;
    }

    pub fn terminal_caret_right(&mut self) {
        self.clamp_caret();
        let len = self.terminal_input.len();
        if self.terminal_input_caret >= len {
            return;
        }
        let mut next = self.terminal_input_caret + 1;
        while next < len && !self.terminal_input.is_char_boundary(next) {
            next += 1;
        }
        self.terminal_input_caret = next;
    }

    pub fn terminal_caret_home(&mut self) {
        self.terminal_input_caret = 0;
    }

    pub fn terminal_caret_end(&mut self) {
        self.terminal_input_caret = self.terminal_input.len();
    }

    /// Ctrl-W: delete the word before the caret.
    pub fn terminal_delete_word_back(&mut self) {
        self.clamp_caret();
        let at = self.terminal_input_caret;
        if at == 0 {
            return;
        }
        let prefix = &self.terminal_input[..at];
        let trimmed_end = prefix.trim_end_matches(char::is_whitespace);
        let cut = trimmed_end
            .rfind(char::is_whitespace)
            .map(|i| i + 1)
            .unwrap_or(0);
        self.terminal_input.replace_range(cut..at, "");
        self.terminal_input_caret = cut;
    }

    /// Ctrl-U: delete from the caret back to the start of the line.
    pub fn terminal_kill_to_start(&mut self) {
        self.clamp_caret();
        let at = self.terminal_input_caret;
        self.terminal_input.replace_range(0..at, "");
        self.terminal_input_caret = 0;
    }

    /// Ctrl-K: delete from the caret to the end of the line.
    pub fn terminal_kill_to_end(&mut self) {
        self.clamp_caret();
        let at = self.terminal_input_caret;
        self.terminal_input.truncate(at);
    }

    // ── Running Warp block control ──────────────────────────────────────────

    /// The id of the most recent block that is still running, if any.
    pub fn active_running_block_id(&self) -> Option<String> {
        self.terminal_blocks
            .iter()
            .rev()
            .find(|b| b.is_running)
            .map(|b| b.id.clone())
    }

    /// Send the current prompt line to the running block's stdin (answering an
    /// interactive prompt), terminated by a newline. Returns true if a running
    /// block consumed it.
    pub fn send_input_to_running_block(&mut self) -> bool {
        let Some(id) = self.active_running_block_id() else {
            return false;
        };
        let mut payload = std::mem::take(&mut self.terminal_input);
        self.terminal_input_caret = 0;
        payload.push('\n');
        crate::terminal_pty::warp_write_stdin(&id, payload.as_bytes());
        true
    }

    /// Ctrl-C in Warp mode: interrupt the running block if there is one.
    /// Returns true if an interrupt was sent.
    pub fn interrupt_running_block(&mut self) -> bool {
        if let Some(id) = self.active_running_block_id() {
            crate::terminal_pty::warp_interrupt(&id);
            true
        } else {
            false
        }
    }

    /// Forcibly kill a running block's process (Stop button).
    pub fn kill_running_block(&mut self, id: &str) {
        crate::terminal_pty::warp_kill(id);
    }

    /// Kill every still-running block's process. Used before clearing blocks so
    /// nothing is left running headless in the background.
    pub fn kill_all_running_blocks(&mut self) {
        for b in &self.terminal_blocks {
            if b.is_running {
                crate::terminal_pty::warp_kill(&b.id);
            }
        }
    }

    /// Synchronously performs high-speed live web & encyclopedia research
    /// using Wikipedia OpenSearch API and DuckDuckGo Instant HTML search with a strict timeout.
    pub fn sync_perplexity_research(query: &str) -> Option<(String, String)> {
        let clean_query = query
            .replace("@Web", " ")
            .replace("@Perplexity", " ")
            .replace("@Wiki", " ")
            .replace("@Search", " ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");

        let query_term = clean_query.trim();
        if query_term.is_empty() {
            return None;
        }

        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_millis(3500))
            .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36")
            .danger_accept_invalid_certs(true)
            .build()
            .ok()?;

        let mut citations = Vec::new();

        // 1. Wikipedia Encyclopedia OpenSearch API
        let wiki_url = format!(
            "https://en.wikipedia.org/w/api.php?action=opensearch&search={}&limit=3&namespace=0&format=json",
            urlencoding::encode(query_term)
        );
        if let Ok(resp) = client.get(&wiki_url).send() {
            if resp.status().is_success() {
                if let Ok(json_val) = resp.json::<serde_json::Value>() {
                    if let (Some(titles), Some(snippets), Some(urls)) = (
                        json_val.get(1).and_then(|v| v.as_array()),
                        json_val.get(2).and_then(|v| v.as_array()),
                        json_val.get(3).and_then(|v| v.as_array()),
                    ) {
                        for (i, t) in titles.iter().enumerate() {
                            let title_str = t.as_str().unwrap_or("");
                            let snippet_str = snippets.get(i).and_then(|s| s.as_str()).unwrap_or("");
                            let url_str = urls.get(i).and_then(|u| u.as_str()).unwrap_or("");
                            if !url_str.is_empty() && !title_str.is_empty() && !snippet_str.is_empty() {
                                citations.push((
                                    format!("{} (Wikipedia Encyclopedia)", title_str),
                                    "en.wikipedia.org".to_string(),
                                    url_str.to_string(),
                                    snippet_str.to_string(),
                                ));
                            }
                        }
                    }
                }
            }
        }

        // 2. DuckDuckGo Instant HTML Search
        let ddg_url = format!("https://html.duckduckgo.com/html/?q={}", urlencoding::encode(query_term));
        if let Ok(resp) = client.get(&ddg_url).send() {
            if resp.status().is_success() {
                if let Ok(html) = resp.text() {
                    let re = regex::Regex::new(r#"(?s)<a\s+class="result__url"[^>]*href="([^"]+)"[^>]*>(.*?)</a>.*?<a\s+class="result__snippet"[^>]*>(.*?)</a>"#);
                    if let Ok(regex) = re {
                        // Compile the HTML-tag stripper once, not per result row.
                        let tag_re = regex::Regex::new(r"<[^>]*>").unwrap();
                        for cap in regex.captures_iter(&html).take(4) {
                            let raw_href = cap.get(1).map(|m| m.as_str()).unwrap_or("");
                            let title_raw = cap.get(2).map(|m| m.as_str()).unwrap_or("");
                            let snippet_raw = cap.get(3).map(|m| m.as_str()).unwrap_or("");

                            let clean_url = if raw_href.contains("uddg=") {
                                if let Some(pos) = raw_href.find("uddg=") {
                                    let sub = &raw_href[pos + 5..];
                                    let end = sub.find('&').unwrap_or(sub.len());
                                    urlencoding::decode(&sub[..end]).unwrap_or_else(|_| raw_href.into()).to_string()
                                } else {
                                    raw_href.to_string()
                                }
                            } else {
                                raw_href.to_string()
                            };

                            let clean_title = tag_re.replace_all(title_raw, "").trim().to_string();
                            let clean_snippet = tag_re.replace_all(snippet_raw, "").trim().to_string();

                            let domain = clean_url
                                .strip_prefix("https://")
                                .or_else(|| clean_url.strip_prefix("http://"))
                                .and_then(|rest| rest.split('/').next())
                                .unwrap_or("web")
                                .to_string();

                            if !clean_url.is_empty() && (!clean_title.is_empty() || !clean_snippet.is_empty())
                                && !citations.iter().any(|c| c.2 == clean_url) {
                                    citations.push((clean_title, domain, clean_url, clean_snippet));
                                }
                        }
                    }
                }
            }
        }

        if citations.is_empty() {
            return None;
        }

        let badge_name = if query_term.len() > 28 {
            format!("{}...", query_term.chars().take(28).collect::<String>())
        } else {
            query_term.to_string()
        };

        let mut grounding_block = format!(
            "\n\n[Perplexity Grounding Engine: Live Web & Encyclopedia Citations for \"{}\"]\n",
            query_term
        );
        for (idx, (title, domain, url, snippet)) in citations.iter().enumerate() {
            grounding_block.push_str(&format!(
                "[{}] **{}** ({})\nURL: {}\nSummary: {}\n\n",
                idx + 1, title, domain, url, snippet
            ));
        }
        grounding_block.push_str(
            "[Grounding Directive: Cite statements using [1], [2] referencing the verified sources above. Maintain absolute factual rigor.]\n"
        );

        Some((badge_name, grounding_block))
    }

    /// Sends a prompt to the agent. Returns false when nothing was sent
    /// (empty prompt, or an agent turn is already running).
    pub fn send_ai_prompt(&mut self, prompt: &str) -> bool {
        if self.acp.is_active() {
            return self.send_acp_prompt(prompt);
        }
        let trimmed = prompt.trim();
        if trimmed.is_empty() || self.is_agent_thinking {
            return false;
        }

        let now = chrono::Local::now().format("%H:%M:%S").to_string();

        // 1. Add user message
        let mut user_msg = ChatMessage::user(trimmed.to_string());
        user_msg.timestamp = now.clone();
        self.chat_messages.push(user_msg);
        self.sync_active_thread();

        self.composer_input.clear();
        self.is_agent_thinking = true;
        self.thinking_start_instant = Some(std::time::Instant::now());

        // 2. Scan for @file mentions and resolve content
        let mut context_preamble = String::new();

        // 2·0. The active agent profile's instructions lead the preamble, so a
        // "review only" profile really constrains the turn rather than being a
        // label on a settings page.
        if let Some(profile) = self
            .agent_profiles
            .iter()
            .find(|p| p.name == self.active_profile)
            .filter(|p| !p.instructions.trim().is_empty())
        {
            context_preamble.push_str(&format!(
                "[agent profile: {}]\n{}\n\n",
                profile.name,
                profile.instructions.trim()
            ));
        }

        // 2a. Perplexity Live Research & Fact Grounding (triggered by @Web, @Perplexity, @Wiki, @Search)
        let is_web_research = trimmed.contains("@Web")
            || trimmed.contains("@Perplexity")
            || trimmed.contains("@Wiki")
            || trimmed.contains("@Search");
        if is_web_research {
            if let Some((badge_name, grounding)) = Self::sync_perplexity_research(trimmed) {
                if let Some(last_msg) = self.chat_messages.last_mut() {
                    last_msg.context.push(crate::state::agent::AttachedContext {
                        kind: "web".to_string(),
                        id: "perplexity".to_string(),
                        name: badge_name,
                        path: None,
                    });
                }
                context_preamble.push_str(&grounding);
            }
        }

        for word in trimmed.split_whitespace() {
            if let Some(rest) = word.strip_prefix('@') {
                if rest == "Web" || rest == "Perplexity" || rest == "Wiki" || rest == "Search" || rest == "Codebase" || rest == "Docs" {
                    continue;
                }
                let clean_path = rest.trim_matches(|c: char| {
                    !c.is_alphanumeric() && c != '.' && c != '/' && c != '\\' && c != '_'
                });
                let full_path = self.workspace_root.join(clean_path);
                if full_path.exists() && full_path.is_file() {
                    if let Ok(c) = std::fs::read_to_string(&full_path) {
                        let snippet = if c.len() > 4000 {
                            format!("{}...\n[truncated]", &c[..4000])
                        } else {
                            c
                        };
                        context_preamble.push_str(&format!(
                            "\n\n[Referenced File: {}]\n```\n{}\n```\n",
                            clean_path, snippet
                        ));
                    }
                }
            }
        }

        if self.vision_chat_enabled {
            if let Some(tab) = self.active_tab() {
                let path = tab.path.clone();
                let snippet = tab.content();
                let head: String = snippet.chars().take(2000).collect();
                context_preamble.push_str(&format!(
                    "\n\n[Vision Grounding: Focused Editor File: {}]\n```\n{}\n```\n",
                    path, head
                ));
            }
        }

        // 3. Prepare conversation history for backend Sentient engine
        // Sliding-window context bounding for 24/7 continuous operation:
        // Keep at most the last 20 messages to ensure local models (8K-32K) stay within context limits.
        let msg_slice: Vec<ChatMessage> = if self.chat_messages.len() > 20 {
            let mut slice: Vec<ChatMessage> = self.chat_messages[self.chat_messages.len() - 20..].to_vec();
            // Strict local tool templates (Qwen3.5/Qwen3.8) reject a message list
            // with no plain user turn. A tool-heavy run can leave the last-20
            // window as pure assistant/tool messages, so re-anchor the original
            // user query when the tail lost it — otherwise the whole turn 400s.
            if !slice.iter().any(|m| m.is_user) {
                if let Some(first_user) = self.chat_messages.iter().find(|m| m.is_user) {
                    slice.insert(0, first_user.clone());
                }
            }
            slice
        } else {
            self.chat_messages[..].to_vec()
        };

        let mut engine_messages: Vec<::engine::domain::ai::engine::types::ChatMessage> =
            Vec::new();
        for msg in msg_slice {
            let role = if msg.is_user {
                "user".to_string()
            } else {
                "assistant".to_string()
            };
            let content = msg.text.clone();
            engine_messages.push(::engine::domain::ai::engine::types::ChatMessage {
                role,
                content: Some(
                    ::engine::domain::ai::engine::types::MessageContent::Text(content),
                ),
                tool_calls: None,
                tool_call_id: None,
                metadata: None,
            });
        }

        if !context_preamble.is_empty() {
            if let Some(last) = engine_messages.last_mut() {
                if let Some(::engine::domain::ai::engine::types::MessageContent::Text(
                    ref mut t,
                )) = last.content
                {
                    t.push_str(&context_preamble);
                }
            }
        }

        // Mandatory plan approval (real setting): inject the sign-off directive
        // as a system message so the agent actually gates on it.
        if self.require_plan_approval
            && self.agent_mode != "Chat"
            && self.agent_mode != "Ask"
        {
            engine_messages.insert(
                0,
                ::engine::domain::ai::engine::types::ChatMessage {
                    role: "system".to_string(),
                    content: Some(
                        ::engine::domain::ai::engine::types::MessageContent::Text(
                            "MANDATORY WORKFLOW: before making any file modification, write an implementation_plan.md summarizing the change and WAIT for explicit user approval in chat. Do not call write_to_file or replace_file_content until the user approves the plan.".to_string(),
                        ),
                    ),
                    tool_calls: None,
                    tool_call_id: None,
                    metadata: None,
                },
            );
        }

        let engine = self.ensure_services().state.ai.engine.clone();
        let display_model = self.agent_model.clone();
        // Cloud models picked from a live BYOK listing carry the provider's own
        // model id — pass it through verbatim. Only local/legacy display names
        // go through the rewriting table.
        let model = match &self.agent_model_provider {
            Some(_) => display_model.clone(),
            None => Self::resolve_ai_model_id(&display_model),
        };
        if (model.to_lowercase().contains("tartarus")
            || display_model.to_lowercase().contains("tartarus")
            || model.to_lowercase().contains("escha")
            || display_model.to_lowercase().contains("escha")
            || Self::is_ternary_bonsai(&model)
            || Self::is_ternary_bonsai(&display_model))
            && self.ai_inference_backend != "lemonade" {
                self.ai_inference_backend = "kortex".to_string();
                self.ensure_kortex_server_running();
            }
        let (provider, inference_url) = self.resolve_ai_provider_and_url(&display_model);
        let mode = self.agent_mode.clone();
        let reasoning_enabled = self.reasoning_active;
        let is_chat = mode == "Chat" || mode == "Ask";

        let req = ::engine::domain::ai::engine::types::AiRequest {
            provider,
            model,
            messages: engine_messages,
            temperature: Some(self.agent_temperature),
            autonomous: !is_chat,
            mode: Some(mode),
            cyber_mode: None,
            root_access: None,
            inference_url,
            tools: None,
            reasoning_budget: Some(self.agent_reasoning_budget),
            reasoning_effort: Some(
                self.agent_reasoning_effort.to_lowercase(),
            ),
            reasoning_enabled: Some(reasoning_enabled),
            feature: Some("Chat".to_string()),
        };

        // 4. Initialize AI turn state
        let turn = self.ai_turn.clone();
        {
            if let Ok(mut t) = turn.lock() {
                t.reset();
            }
        }

        let streamed_content = turn.lock().unwrap_or_else(|e| e.into_inner()).streamed_content.clone();
        let streamed_thoughts = turn.lock().unwrap_or_else(|e| e.into_inner()).streamed_thoughts.clone();
        let tool_calls = turn.lock().unwrap_or_else(|e| e.into_inner()).tool_calls.clone();
        let live_tokens_count = turn.lock().unwrap_or_else(|e| e.into_inner()).live_tokens_count.clone();
        let live_tokens_per_sec = turn.lock().unwrap_or_else(|e| e.into_inner()).live_tokens_per_sec.clone();
        let live_elapsed_secs = turn.lock().unwrap_or_else(|e| e.into_inner()).live_elapsed_secs.clone();
        let live_mtp_rate = turn.lock().unwrap_or_else(|e| e.into_inner()).live_mtp_rate.clone();
        let final_metrics = turn.lock().unwrap_or_else(|e| e.into_inner()).final_metrics.clone();

        let in_thinking = Arc::new(std::sync::atomic::AtomicBool::new(false));

        let on_chunk = Some(Arc::new(move |chunk: &str| {
            if chunk.is_empty() {
                return;
            }

            // 1. Intercept [METRICS:{...}]
            if let Some(start_pos) = chunk.find("[METRICS:") {
                if let Some(end_pos) = chunk[start_pos..].find(']') {
                    let json_str = &chunk[start_pos + 9..start_pos + end_pos];
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(json_str) {
                        let pred_tps = v.get("predicted_per_second").and_then(|x| x.as_f64());
                        let pred_n = v.get("predicted_n").and_then(|x| x.as_u64()).map(|n| n as usize);
                        let pred_ms = v.get("predicted_ms").and_then(|x| x.as_f64());
                        let prompt_tps = v.get("prompt_per_second").and_then(|x| x.as_f64());
                        let prompt_ms = v.get("prompt_ms").and_then(|x| x.as_f64());
                        let cache_n = v.get("cache_n").and_then(|x| x.as_u64()).map(|n| n as usize);
                        let draft_n = v.get("draft_n").and_then(|x| x.as_u64()).map(|n| n as usize);
                        let draft_accepted = v.get("draft_n_accepted").and_then(|x| x.as_u64()).map(|n| n as usize);
                        let mtp_rate = if let (Some(acc), Some(d)) = (draft_accepted, draft_n) {
                            if d > 0 { Some((acc as f64 / d as f64) * 100.0) } else { None }
                        } else { None };

                        if let Some(tps) = pred_tps {
                            if let Ok(mut s) = live_tokens_per_sec.lock() { *s = tps; }
                        }
                        if let Some(rate) = mtp_rate {
                            if let Ok(mut m) = live_mtp_rate.lock() { *m = Some(rate); }
                        }
                        if let Some(n) = pred_n {
                            if let Ok(mut c) = live_tokens_count.lock() { *c = n; }
                        }

                        let metrics = TokenMetrics {
                            predicted_per_second: pred_tps,
                            predicted_tokens: pred_n,
                            predicted_ms: pred_ms,
                            prompt_per_second: prompt_tps,
                            prompt_ms,
                            cache_n,
                            draft_tokens: draft_n,
                            draft_accepted,
                            mtp_acceptance_rate: mtp_rate,
                        };
                        if let Ok(mut fm) = final_metrics.lock() {
                            *fm = Some(metrics);
                        }
                    }
                }
                return;
            }

            // 2. Intercept [STREAM_STATS:{...}]
            if let Some(start_pos) = chunk.find("[STREAM_STATS:") {
                if let Some(end_pos) = chunk[start_pos..].find(']') {
                    let json_str = &chunk[start_pos + 14..start_pos + end_pos];
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(json_str) {
                        if let Some(cnt) = v.get("tokens").and_then(|x| x.as_u64()) {
                            if let Ok(mut c) = live_tokens_count.lock() { *c = cnt as usize; }
                        }
                        if let Some(tps) = v.get("tps").and_then(|x| x.as_f64()) {
                            if let Ok(mut s) = live_tokens_per_sec.lock() { *s = tps; }
                        }
                        if let Some(el) = v.get("elapsed").and_then(|x| x.as_f64()) {
                            if let Ok(mut e) = live_elapsed_secs.lock() { *e = el; }
                        }
                    }
                }
                return;
            }

            // 3. Intercept [TOOL_START:{...}]
            if let Some(start_pos) = chunk.find("[TOOL_START:") {
                if let Some(end_pos) = chunk[start_pos..].find(']') {
                    let json_str = &chunk[start_pos + 12..start_pos + end_pos];
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(json_str) {
                        let name = v.get("name").and_then(|x| x.as_str()).unwrap_or("").to_string();
                        let args = v.get("args").and_then(|x| x.as_str()).unwrap_or("").to_string();
                        if !name.is_empty() {
                            if let Ok(mut tc) = tool_calls.lock() {
                                tc.push(ChatToolCall {
                                    name,
                                    args,
                                    output: None,
                                    completed: false,
                                    duration_ms: None,
                                });
                            }
                        }
                    }
                }
                return;
            }

            // 4. Intercept [TOOL_END:{...}]
            if let Some(start_pos) = chunk.find("[TOOL_END:") {
                if let Some(end_pos) = chunk[start_pos..].find(']') {
                    let json_str = &chunk[start_pos + 10..start_pos + end_pos];
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(json_str) {
                        let name = v.get("name").and_then(|x| x.as_str()).unwrap_or("");
                        if let Ok(mut tc) = tool_calls.lock() {
                            if let Some(tool) = tc.iter_mut().rev().find(|t| t.name == name && !t.completed) {
                                tool.completed = true;
                            }
                        }
                    }
                }
                return;
            }

            // 5. Stateful thinking tags & reasoning extraction
            let mut remaining = chunk;
            while !remaining.is_empty() {
                if in_thinking.load(std::sync::atomic::Ordering::SeqCst) {
                    if let Some(end_pos) = remaining.find("</think>") {
                        let thought_part = &remaining[..end_pos];
                        if !thought_part.is_empty() {
                            append_capped(&streamed_thoughts, thought_part, THOUGHT_BUF_CAP);
                        }
                        in_thinking.store(false, std::sync::atomic::Ordering::SeqCst);
                        remaining = &remaining[end_pos + 8..];
                    } else {
                        append_capped(&streamed_thoughts, remaining, THOUGHT_BUF_CAP);
                        break;
                    }
                } else {
                    if let Some(start_pos) = remaining.find("<think>") {
                        let content_part = &remaining[..start_pos];
                        if !content_part.is_empty() {
                            append_capped(&streamed_content, content_part, STREAM_BUF_CAP);
                        }
                        in_thinking.store(true, std::sync::atomic::Ordering::SeqCst);
                        remaining = &remaining[start_pos + 7..];
                    } else {
                        append_capped(&streamed_content, remaining, STREAM_BUF_CAP);
                        break;
                    }
                }
            }
        }) as Arc<dyn Fn(&str) + Send + Sync>);

        // 5. Spawn autonomous loop execution on background thread with Tokio runtime
        let turn_clone = turn.clone();
        std::thread::Builder::new()
            .name("ai-autonomous-loop".to_string())
            .spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build();

                let now = chrono::Local::now().format("%H:%M:%S").to_string();

                if let Ok(rt) = rt {
                    let result = rt.block_on(async { engine.autonomous_loop(req, on_chunk).await });

                    if let Ok(mut t) = turn_clone.lock() {
                        t.is_running = false;
                        let thoughts = t
                            .streamed_thoughts
                            .lock()
                            .map(|s| s.clone())
                            .unwrap_or_default();
                        let tool_calls =
                            t.tool_calls.lock().map(|tc| tc.clone()).unwrap_or_default();
                        let token_metrics =
                            t.final_metrics.lock().ok().and_then(|m| m.clone());

                        let final_msg = match result {
                            Ok(content) => {
                                let stream_txt = t
                                    .streamed_content
                                    .lock()
                                    .map(|s| s.clone())
                                    .unwrap_or_default();
                                let text = if content.trim().is_empty() {
                                    stream_txt
                                } else {
                                    content
                                };
                                let mut msg = ChatMessage::assistant(text);
                                msg.thoughts = if thoughts.trim().is_empty() {
                                    None
                                } else {
                                    Some(thoughts)
                                };
                                msg.tool_calls = tool_calls;
                                msg.token_metrics = token_metrics;
                                msg.timestamp = now;
                                msg
                            }
                            Err(e) => {
                                let err_str = e.to_string();
                                let advice = if err_str.contains("refused")
                                    || err_str.contains("connect")
                                    || err_str.contains("error sending request")
                                    || err_str.contains("timeout")
                                {
                                    "\nTip: Local models are prioritized. Verify Lemonade daemon on 127.0.0.1:13305 or llama-server on :8001 and allow GPU VRAM loading."
                                } else {
                                    ""
                                };
                                let mut msg =
                                    ChatMessage::assistant(format!("[Local AI notice]: {err_str}{advice}"));
                                msg.timestamp = now;
                                msg
                            }
                        };

                        if let Ok(mut fin) = t.finished_turn.lock() {
                            *fin = Some(final_msg);
                        }
                    }
                }
            })
            .expect("Failed to spawn ai agent loop thread");

        true
    }

    pub fn api_keys_file_path() -> PathBuf {
        let appdata = std::env::var("APPDATA").unwrap_or_else(|_| ".".to_string());
        PathBuf::from(appdata).join("vscodium-rust").join("api_keys.json")
    }

    pub fn read_initial_api_key(json_key: &str, env_var: &str) -> String {
        if let Ok(val) = std::env::var(env_var) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
        if env_var == "GEMINI_API_KEY" {
            if let Ok(val) = std::env::var("GOOGLE_API_KEY") {
                let trimmed = val.trim();
                if !trimmed.is_empty() {
                    return trimmed.to_string();
                }
            }
        }
        if env_var == "MODELSCOPE_API_KEY" {
            if let Ok(val) = std::env::var("MODELSCOPE_TOKEN") {
                let trimmed = val.trim();
                if !trimmed.is_empty() {
                    return trimmed.to_string();
                }
            }
        }
        let p = Self::api_keys_file_path();
        if let Ok(content) = std::fs::read_to_string(&p) {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&content) {
                if let Some(k) = v.get(json_key).and_then(|s| s.as_str()) {
                    let trimmed = k.trim();
                    if !trimmed.is_empty() {
                        return trimmed.to_string();
                    }
                }
                if json_key == "google" {
                    if let Some(k) = v.get("gemini").and_then(|s| s.as_str()) {
                        let trimmed = k.trim();
                        if !trimmed.is_empty() {
                            return trimmed.to_string();
                        }
                    }
                }
                if json_key == "modelscope" {
                    if let Some(k) = v.get("modelscope_api_key").and_then(|s| s.as_str()) {
                        let trimmed = k.trim();
                        if !trimmed.is_empty() {
                            return trimmed.to_string();
                        }
                    }
                }
            }
        }
        String::new()
    }

    pub fn set_and_save_api_key(&mut self, provider: &str, key: String) {
        let trimmed = key.trim().to_string();
        let (env_var, json_key) = match provider.to_lowercase().as_str() {
            "anthropic" | "claude" => ("ANTHROPIC_API_KEY", "anthropic"),
            "openai" | "gpt" => ("OPENAI_API_KEY", "openai"),
            "google" | "gemini" => ("GEMINI_API_KEY", "google"),
            "deepseek" => ("DEEPSEEK_API_KEY", "deepseek"),
            "modelscope" | "qwen" => ("MODELSCOPE_API_KEY", "modelscope"),
            _ => ("OPENAI_API_KEY", "openai"),
        };

        match json_key {
            "anthropic" => self.anthropic_api_key = trimmed.clone(),
            "openai" => self.openai_api_key = trimmed.clone(),
            "google" => self.gemini_api_key = trimmed.clone(),
            "deepseek" => self.deepseek_api_key = trimmed.clone(),
            "modelscope" => self.modelscope_api_key = trimmed.clone(),
            _ => {}
        }

        std::env::set_var(env_var, &trimmed);
        if json_key == "google" {
            std::env::set_var("GOOGLE_API_KEY", &trimmed);
        }
        if json_key == "modelscope" {
            std::env::set_var("MODELSCOPE_TOKEN", &trimmed);
        }

        let p = Self::api_keys_file_path();
        let mut json_obj = if let Ok(content) = std::fs::read_to_string(&p) {
            serde_json::from_str::<serde_json::Value>(&content).unwrap_or_else(|_| serde_json::json!({}))
        } else {
            serde_json::json!({})
        };

        if let Some(map) = json_obj.as_object_mut() {
            map.insert(json_key.to_string(), serde_json::Value::String(trimmed));
            if json_key == "google" {
                map.insert("gemini".to_string(), serde_json::Value::String(self.gemini_api_key.clone()));
            }
            if json_key == "modelscope" {
                map.insert("modelscope_api_key".to_string(), serde_json::Value::String(self.modelscope_api_key.clone()));
            }
        }

        if let Some(parent) = p.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(formatted) = serde_json::to_string_pretty(&json_obj) {
            let _ = std::fs::write(&p, formatted);
        }
    }

    pub fn remove_and_save_api_key(&mut self, provider: &str) {
        let (env_var, json_key) = match provider.to_lowercase().as_str() {
            "anthropic" | "claude" => ("ANTHROPIC_API_KEY", "anthropic"),
            "openai" | "gpt" => ("OPENAI_API_KEY", "openai"),
            "google" | "gemini" => ("GEMINI_API_KEY", "google"),
            "deepseek" => ("DEEPSEEK_API_KEY", "deepseek"),
            "modelscope" | "qwen" => ("MODELSCOPE_API_KEY", "modelscope"),
            _ => ("OPENAI_API_KEY", "openai"),
        };

        match json_key {
            "anthropic" => self.anthropic_api_key.clear(),
            "openai" => self.openai_api_key.clear(),
            "google" => self.gemini_api_key.clear(),
            "deepseek" => self.deepseek_api_key.clear(),
            "modelscope" => self.modelscope_api_key.clear(),
            _ => {}
        }

        std::env::remove_var(env_var);
        if json_key == "google" {
            std::env::remove_var("GOOGLE_API_KEY");
        }
        if json_key == "modelscope" {
            std::env::remove_var("MODELSCOPE_TOKEN");
        }

        let p = Self::api_keys_file_path();
        if let Ok(content) = std::fs::read_to_string(&p) {
            if let Ok(mut json_obj) = serde_json::from_str::<serde_json::Value>(&content) {
                if let Some(map) = json_obj.as_object_mut() {
                    map.remove(json_key);
                    if json_key == "google" {
                        map.remove("gemini");
                    }
                    if json_key == "modelscope" {
                        map.remove("modelscope_api_key");
                    }
                }
                if let Ok(formatted) = serde_json::to_string_pretty(&json_obj) {
                    let _ = std::fs::write(&p, formatted);
                }
            }
        }
    }

    pub fn resolve_ai_model_id(display_name: &str) -> String {
        let m = display_name.trim();
        if m.eq_ignore_ascii_case("claude 3.5 sonnet") || m.eq_ignore_ascii_case("claude-3.5-sonnet") {
            return "claude-3-5-sonnet-20241022".to_string();
        }
        if m.eq_ignore_ascii_case("claude 3.7 sonnet") || m.eq_ignore_ascii_case("claude-3.7-sonnet") {
            return "claude-3-7-sonnet-20250219".to_string();
        }
        if m.eq_ignore_ascii_case("gemini 1.5 pro") || m.eq_ignore_ascii_case("gemini-1.5-pro") {
            return "gemini-1.5-pro".to_string();
        }
        if m.eq_ignore_ascii_case("gemini 2.0 flash") || m.eq_ignore_ascii_case("gemini-2.0-flash") {
            return "gemini-2.0-flash".to_string();
        }
        if m.eq_ignore_ascii_case("gpt-4o") {
            return "gpt-4o".to_string();
        }
        if m.eq_ignore_ascii_case("gpt-4o-mini") {
            return "gpt-4o-mini".to_string();
        }
        if m.eq_ignore_ascii_case("deepseek v3") || m.eq_ignore_ascii_case("deepseek-v3") {
            return "deepseek-chat".to_string();
        }
        if m.eq_ignore_ascii_case("deepseek r1") || m.eq_ignore_ascii_case("deepseek-r1") {
            return "deepseek-reasoner".to_string();
        }
        if m.eq_ignore_ascii_case("qwen 2.5 coder (modelscope)")
            || m.eq_ignore_ascii_case("qwen-2.5-coder-32b")
            || m.eq_ignore_ascii_case("qwen2.5-coder-32b")
            || m.eq_ignore_ascii_case("qwen 2.5 coder 32b")
        {
            return "Qwen/Qwen2.5-Coder-32B-Instruct".to_string();
        }
        if m.eq_ignore_ascii_case("qwen max (modelscope)")
            || m.eq_ignore_ascii_case("qwen max")
            || m.eq_ignore_ascii_case("qwen-max")
        {
            return "qwen-max".to_string();
        }
        if m.eq_ignore_ascii_case("qwen plus (modelscope)")
            || m.eq_ignore_ascii_case("qwen plus")
            || m.eq_ignore_ascii_case("qwen-plus")
        {
            return "qwen-plus".to_string();
        }
        if m.eq_ignore_ascii_case("qwen turbo (modelscope)")
            || m.eq_ignore_ascii_case("qwen turbo")
            || m.eq_ignore_ascii_case("qwen-turbo")
        {
            return "qwen-turbo".to_string();
        }
        if m.eq_ignore_ascii_case("qwen 3.8 turbo fable")
            || m.eq_ignore_ascii_case("qwen 3.8 turbo")
            || m.eq_ignore_ascii_case("qwen 3.8 fable")
            || m.eq_ignore_ascii_case("qwen 3.8 mtp")
            || m.eq_ignore_ascii_case("qwen 3.8 cold fusion")
            || m.eq_ignore_ascii_case("davidau qwen 3.8")
            || m.eq_ignore_ascii_case("qwen3.8-27b-turbo-fable")
            || m.to_lowercase().contains("turbo-fable")
        {
            return "Qwen3.8-27B-TURBO-Fable-Cold-Fusion-735-882-Heretic-Uncensored-NEO-CODER-MAX-MTP.gguf".to_string();
        }
        if m.eq_ignore_ascii_case("cyberpal")
            || m.eq_ignore_ascii_case("cyberpal 2.0")
            || m.eq_ignore_ascii_case("cyberpal 20b")
            || m.eq_ignore_ascii_case("cyberpal-20b")
            || m.eq_ignore_ascii_case("cyberpal2.0-20b")
            || m.to_lowercase().contains("cyberpal")
        {
            return "CyberPal2.0-20B-Threat-Management-SecOps.gguf".to_string();
        }
        if m.eq_ignore_ascii_case("qwen 3.8 27b")
            || m.eq_ignore_ascii_case("qwen 3.8 · lemonade")
            || m.eq_ignore_ascii_case("qwen 3.8")
            || m.eq_ignore_ascii_case("qwen3.8")
            || m.eq_ignore_ascii_case("qwen-3.8-27b")
            || m.eq_ignore_ascii_case("qwen 3.8 27b cyber agentic")
            || m.eq_ignore_ascii_case("qwen 3.8 cyber")
            || m.eq_ignore_ascii_case("qwen 3.8 uncensored")
        {
            return "Qwen3.8-27B-Uncensored-Cyber-IQ4_XS-imatrix-fromq8.gguf".to_string();
        }
        if m.eq_ignore_ascii_case("qwen 0.5b")
            || m.eq_ignore_ascii_case("qwen 0.5b · lemonade")
            || m.eq_ignore_ascii_case("qwen 0.8b")
            || m.eq_ignore_ascii_case("hades 0.5b")
            || m.eq_ignore_ascii_case("qwen-0.5b-featherweight")
            || m.eq_ignore_ascii_case("tartarus")
            || m.eq_ignore_ascii_case("tartarus 0.5b")
            || m.eq_ignore_ascii_case("tartarus reflex")
            || m.eq_ignore_ascii_case("tartarus-0.5b-reflex")
            || m.eq_ignore_ascii_case("tartarus_0.5b_reflex_merged")
            || m.eq_ignore_ascii_case("tartarus_0.5b_reflex_merged-q8_0.gguf")
            || m.to_lowercase().contains("tartarus")
        {
            return "tartarus_0.5b_reflex_merged-Q8_0.gguf".to_string();
        }

        if m.eq_ignore_ascii_case("qwen 3.5 4b")
            || m.eq_ignore_ascii_case("qwen 3.5 · lemonade")
            || m.eq_ignore_ascii_case("qwen 3.5")
            || m.eq_ignore_ascii_case("qwen3.5")
            || m.eq_ignore_ascii_case("qwen-3.5-4b")
        {
            return "Qwen3.5-4B-GGUF-Q5_K_M".to_string();
        }
        if m.eq_ignore_ascii_case("qwen 3.8 35b")
            || m.eq_ignore_ascii_case("qwen 3.8 35b a3b")
            || m.eq_ignore_ascii_case("qwen 3.8 35b · lemonade")
            || m.eq_ignore_ascii_case("qwen3.8-35b-a3b")
            || m.eq_ignore_ascii_case("qwen3.8-35b-a3b-distill")
            || m.eq_ignore_ascii_case("qwen 3.8 35b a3b distill")
            || m.eq_ignore_ascii_case("qwen3.8-35b")
        {
            return "Qwen3.8-35B-A3B-Q4_K_M.gguf".to_string();
        }
        if m.eq_ignore_ascii_case("escha 35b")
            || m.eq_ignore_ascii_case("escha 35b abliterated")
            || m.eq_ignore_ascii_case("escha 35b deep reasoning")
            || m.eq_ignore_ascii_case("escha 35b · lemonade")
            || m.eq_ignore_ascii_case("escha 35b abliterated (qwen3.6-35b-a3b rocmfp2)")
            || m.eq_ignore_ascii_case("escha")
            || (m.contains("escha") && !m.ends_with(".gguf"))
        {
            return "Qwen3.6-35B-A3B-Escha-W2-ROCmFP2.gguf".to_string();
        }
        if Self::is_ternary_bonsai(m) {
            return "Ternary-Bonsai-27B-Abliterated-LowDeg-Q2_0.gguf".to_string();
        }
        if m.eq_ignore_ascii_case("qwen 3.8 27b (modelscope)")
            || m.eq_ignore_ascii_case("qwen 3.8 (modelscope)")
        {
            return "Qwen/Qwen3.8-27B".to_string();
        }
        if m.eq_ignore_ascii_case("qwen 3.5 35b (modelscope)") {
            return "Qwen/Qwen3.5-35B-A3B".to_string();
        }
        if m.eq_ignore_ascii_case("deepseek v4 pro (modelscope)") {
            return "deepseek-ai/DeepSeek-V4-Pro".to_string();
        }
        if m.eq_ignore_ascii_case("deepseek v4.1 flash (modelscope)") {
            return "deepseek-ai/DeepSeek-V4.1-Flash".to_string();
        }
        if m.eq_ignore_ascii_case("deepseek v3 (modelscope)") {
            return "deepseek-ai/DeepSeek-V3".to_string();
        }
        if m.eq_ignore_ascii_case("deepseek r1 (modelscope)") {
            return "deepseek-ai/DeepSeek-R1".to_string();
        }
        m.to_string()
    }

    pub fn resolve_ai_provider_and_url(&self, model: &str) -> (String, Option<String>) {
        let m = model.to_lowercase();
        // Security policy (real setting): when outbound network is blocked,
        // every request is forced onto a localhost backend — BYOK providers,
        // name hints, and explicit selections are all overridden.
        if self.block_outbound_network {
            if self.ai_inference_backend == "kortex" || self.kortex_server_running {
                return ("kortex".to_string(), Some("http://127.0.0.1:8001".to_string()));
            }
            return ("lemonade".to_string(), Some("http://127.0.0.1:13305".to_string()));
        }
        // 0. Explicit provider recorded when the model was picked from a live
        //    BYOK listing — the source of truth, never guessed from the name,
        //    never silently rerouted to the local backend.
        if let Some(p) = &self.agent_model_provider {
            return (p.clone(), None);
        }
        // Ternary Bonsai & Tartarus Reflex require the custom Kortex / ROCmFPX / Prism llama fork (port 8001)
        // when Kortex is the active backend.
        if self.ai_inference_backend != "lemonade"
            && (Self::is_ternary_bonsai(model)
                || Self::is_ternary_bonsai(&self.agent_model)
                || m.contains("tartarus")
                || self.agent_model.to_lowercase().contains("tartarus"))
            {
                return ("kortex".to_string(), Some("http://127.0.0.1:8001".to_string()));
            }

        // 1. Explicit cloud providers
        if m.contains("modelscope")
            || m == "qwen-max"
            || m == "qwen-plus"
            || m == "qwen-turbo"
            || (m.starts_with("qwen-") && !m.contains("gguf"))
        {
            return ("modelscope".to_string(), None);
        }
        if m.contains("claude") {
            return ("anthropic".to_string(), None);
        }
        if m.contains("gemini") {
            return ("google".to_string(), None);
        }
        if m.contains("gpt-") || m.contains("o1-") || m.contains("o3-") {
            return ("openai".to_string(), None);
        }
        if m.contains("deepseek") && !m.contains("local") && !m.contains("gguf") {
            return ("deepseek".to_string(), None);
        }

        // 2. Local / GGUF backend routing based on user setting & server state
        if self.ai_inference_backend == "lemonade" {
            let u = std::env::var("LEMONADE_URL")
                .unwrap_or_else(|_| "http://127.0.0.1:13305".to_string());
            return ("lemonade".to_string(), Some(u));
        }
        if self.ai_inference_backend == "kortex" || self.kortex_server_running {
            return ("kortex".to_string(), Some("http://127.0.0.1:8001".to_string()));
        }
        if self.ai_inference_backend == "openai" {
            let url = if !self.openai_custom_url.trim().is_empty() {
                self.openai_custom_url.clone()
            } else {
                "http://127.0.0.1:8000/v1".to_string()
            };
            return ("openai".to_string(), Some(url));
        }

        if let Ok(u) = std::env::var("LEMONADE_URL") {
            if !u.trim().is_empty() {
                return ("lemonade".to_string(), Some(u));
            }
        }

        ("lemonade".to_string(), Some("http://127.0.0.1:13305".to_string()))
    }

    pub fn toggle_find_bar(&mut self) {
        self.find_bar_open = !self.find_bar_open;
        if self.find_bar_open {
            self.update_find_matches();
        }
    }

    pub fn update_find_matches(&mut self) {
        if self.find_query.is_empty() {
            self.find_match_count = 0;
            return;
        }

        if let Some(tab) = self.active_tab() {
            let options = crate::editor::engine::find_replace::FindOptions {
                case_sensitive: self.find_case_sensitive,
                whole_word: self.find_whole_word,
                is_regex: self.find_regex,
            };
            let matches = crate::editor::engine::find_replace::FindReplaceEngine::find_all(
                &tab.lines,
                &self.find_query,
                &options,
            );
            self.find_match_count = matches.len();
        } else {
            self.find_match_count = 0;
        }
    }

    pub fn find_next(&mut self) {
        let (query, options, cursor_pos) = match self.active_tab() {
            Some(t) => (
                self.find_query.clone(),
                crate::editor::engine::find_replace::FindOptions {
                    case_sensitive: self.find_case_sensitive,
                    whole_word: self.find_whole_word,
                    is_regex: self.find_regex,
                },
                (t.cursor_row, t.cursor_col),
            ),
            None => return,
        };

        if let Some(tab) = self.active_tab_mut() {
            if let Some(m) = crate::editor::engine::find_replace::FindReplaceEngine::find_next(
                &tab.lines,
                &query,
                &options,
                cursor_pos.0,
                cursor_pos.1,
            ) {
                tab.cursor_row = m.row;
                tab.cursor_col = m.end_col;
                tab.model.set_cursor(m.row, m.end_col);
                if m.row < tab.scroll_row || m.row >= tab.scroll_row + 45 {
                    tab.scroll_row = m.row.saturating_sub(10);
                }
            }
        }
    }

    pub fn find_prev(&mut self) {
        let (query, options, cursor_pos) = match self.active_tab() {
            Some(t) => (
                self.find_query.clone(),
                crate::editor::engine::find_replace::FindOptions {
                    case_sensitive: self.find_case_sensitive,
                    whole_word: self.find_whole_word,
                    is_regex: self.find_regex,
                },
                (t.cursor_row, t.cursor_col),
            ),
            None => return,
        };

        if let Some(tab) = self.active_tab_mut() {
            if let Some(m) = crate::editor::engine::find_replace::FindReplaceEngine::find_prev(
                &tab.lines,
                &query,
                &options,
                cursor_pos.0,
                cursor_pos.1,
            ) {
                tab.cursor_row = m.row;
                tab.cursor_col = m.end_col;
                tab.model.set_cursor(m.row, m.end_col);
                if m.row < tab.scroll_row || m.row >= tab.scroll_row + 45 {
                    tab.scroll_row = m.row.saturating_sub(10);
                }
            }
        }
    }

    pub fn replace_next(&mut self) {
        let (query, repl, options, cursor_pos) = match self.active_tab() {
            Some(t) => (
                self.find_query.clone(),
                self.replace_query.clone(),
                crate::editor::engine::find_replace::FindOptions {
                    case_sensitive: self.find_case_sensitive,
                    whole_word: self.find_whole_word,
                    is_regex: self.find_regex,
                },
                (t.cursor_row, t.cursor_col),
            ),
            None => return,
        };

        if let Some(tab) = self.active_tab_mut() {
            if let Some(m) = crate::editor::engine::find_replace::FindReplaceEngine::find_next(
                &tab.lines,
                &query,
                &options,
                cursor_pos.0,
                cursor_pos.1.saturating_sub(1),
            ) {
                if crate::editor::engine::find_replace::FindReplaceEngine::replace_one(
                    &mut tab.lines,
                    &query,
                    &repl,
                    &options,
                    &m,
                ) {
                    tab.dirty = true;
                    tab.cursor_row = m.row;
                    tab.cursor_col = m.start_col + repl.len();
                    tab.model.set_cursor(tab.cursor_row, tab.cursor_col);
                    tab.model.recompute_inlays_and_lenses();
                }
            }
        }
        self.update_find_matches();
    }

    pub fn replace_all(&mut self) {
        let (query, repl, options) = (
            self.find_query.clone(),
            self.replace_query.clone(),
            crate::editor::engine::find_replace::FindOptions {
                case_sensitive: self.find_case_sensitive,
                whole_word: self.find_whole_word,
                is_regex: self.find_regex,
            },
        );

        if let Some(tab) = self.active_tab_mut() {
            let replaced_count =
                crate::editor::engine::find_replace::FindReplaceEngine::replace_all(
                    &mut tab.lines,
                    &query,
                    &repl,
                    &options,
                );
            if replaced_count > 0 {
                tab.dirty = true;
                tab.model.recompute_inlays_and_lenses();
                self.toast_manager
                    .push_success(&format!("Replaced {replaced_count} occurrences"));
            }
        }
        self.update_find_matches();
    }

    pub fn toggle_hook(&mut self, id: &str) {
        if let Some(hook) = self.agent_hooks.iter_mut().find(|h| h.id == id) {
            hook.enabled = !hook.enabled;
        }
    }

    pub fn add_hook(&mut self, pattern: &str, prompt: &str) {
        let count = self.agent_hooks.len() + 1;
        self.agent_hooks.push(AgentHook {
            id: format!("hook-{count}"),
            pattern: pattern.to_string(),
            prompt: prompt.to_string(),
            enabled: true,
        });
    }

    pub fn delete_hook(&mut self, id: &str) {
        self.agent_hooks.retain(|h| h.id != id);
    }

    /// Route a keystroke into whichever panel text field currently has keyboard
    /// capture. Returns true when the key was consumed.
    pub fn handle_text_capture(&mut self, key: &str, ctrl: bool, shift: bool, alt: bool) -> bool {
        let target = match self.text_capture {
            TextFieldCapture::None => return false,
            other => other,
        };
        let text = match target {
            TextFieldCapture::BrowserUrl => &mut self.browser.url,
            TextFieldCapture::OutlineFilter => &mut self.outline.filter_query,
            TextFieldCapture::ProblemsFilter => &mut self.problems.search_query,
            TextFieldCapture::KeybindingsFilter => &mut self.keybindings.filter_query,
            TextFieldCapture::TerminalFilter => &mut self.terminal_filter_query,
            TextFieldCapture::TrajectoryFilter => &mut self.trajectory_filter,
            TextFieldCapture::RemoteHost => &mut self.remote.host,
            TextFieldCapture::RemoteUser => &mut self.remote.user,
            TextFieldCapture::RemotePort => &mut self.remote.port,
            TextFieldCapture::RemotePath => &mut self.remote.remote_path,
            TextFieldCapture::RemoteCommand => &mut self.remote.command,
            TextFieldCapture::BuildBridgeUrl => &mut self.build_studio.bridge_url,
            TextFieldCapture::BuildBridgeKey => &mut self.build_studio.api_key,
            TextFieldCapture::BuildPrompt => &mut self.build_studio.prompt,
            TextFieldCapture::HistorySearch => &mut self.history_query,
            TextFieldCapture::AutomationName => &mut self.automation_draft_name,
            TextFieldCapture::AutomationPrompt => &mut self.automation_draft_prompt,
            TextFieldCapture::AutomationSchedule => &mut self.automation_draft_schedule,
            TextFieldCapture::VphoneLabel => &mut self.vphone_label,
            TextFieldCapture::VphonePairing => &mut self.vphone_pairing_draft,
            TextFieldCapture::VisualSearch => &mut self.visual.search,
            TextFieldCapture::None => return false,
        };
        match key {
            "escape" | "Escape" | "tab" | "Tab" => {
                self.text_capture = TextFieldCapture::None;
            }
            "enter" | "Enter" | "return" => {
                self.text_capture = TextFieldCapture::None;
                if matches!(target, TextFieldCapture::BrowserUrl) {
                    let url = self.browser.url.trim().to_string();
                    if url.is_empty() {
                        self.toast_manager.push_warning("Enter a URL first");
                    } else {
                        self.browser.navigate(&url);
                    }
                }
            }
            "backspace" | "Backspace" => {
                text.pop();
            }
            "space" | "Space" => text.push(' '),
            _ => {
                let is_named = key.len() > 1
                    && key
                        .chars()
                        .all(|c| c.is_ascii_alphabetic() || c == '-' || c == '+' || c == '.');
                match target {
                    TextFieldCapture::BrowserUrl | TextFieldCapture::TerminalFilter => {
                        if !ctrl && !alt {
                            if is_named {
                                let token = match key {
                                    "comma" => ",",
                                    "period" | "dot" => ".",
                                    "slash" => "/",
                                    "backslash" => "\\",
                                    "minus" | "hyphen" => "-",
                                    "equal" | "equals" => "=",
                                    "semicolon" => ";",
                                    "quote" => "'",
                                    _ => "",
                                };
                                if !token.is_empty() {
                                    text.push_str(token);
                                }
                            } else if let Some(ch) = key.chars().next() {
                                text.push(if shift {
                                    ch.to_ascii_uppercase()
                                } else {
                                    ch
                                });
                            }
                        }
                    }
                    _ => {
                        if is_named {
                            if ctrl || alt {
                                text.push('+');
                            } else {
                                let token = match key {
                                    "comma" => ",",
                                    "period" | "dot" => ".",
                                    "slash" => "/",
                                    "backslash" => "\\",
                                    "minus" | "hyphen" => "-",
                                    "equal" | "equals" => "=",
                                    "semicolon" => ";",
                                    "quote" => "'",
                                    other => other,
                                };
                                if !text.is_empty()
                                    && !text.ends_with(' ')
                                    && !text.ends_with('+')
                                {
                                    text.push('+');
                                }
                                text.push_str(token);
                            }
                        } else if !ctrl && !alt {
                            if let Some(ch) = key.chars().next() {
                                text.push(if shift {
                                    ch.to_ascii_uppercase()
                                } else {
                                    ch
                                });
                            }
                        }
                    }
                }
            }
        }
        true
    }

    /// Deterministic terminal command suggestion based on the real workspace layout.
    /// Returns None when nothing sensible can be suggested.
    pub fn suggest_terminal_command(&self) -> Option<String> {
        if !self.has_workspace {
            return None;
        }
        let root = &self.workspace_root;
        if root.join("Cargo.toml").is_file() {
            return Some("cargo check".to_string());
        }
        if root.join("package.json").is_file() {
            return Some("npm test".to_string());
        }
        if root.join("pyproject.toml").is_file() || root.join("requirements.txt").is_file() {
            return Some("python -m pytest".to_string());
        }
        if root.join("go.mod").is_file() {
            return Some("go test ./...".to_string());
        }
        if !self.scm.branch.is_empty() {
            return Some("git status".to_string());
        }
        None
    }

    /// Re-read the AVD list from the Android SDK emulator binary.
    pub fn refresh_android_avds(&mut self) {
        let mut cmd = std::process::Command::new("emulator");
        cmd.arg("-list-avds");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        let avds = match cmd.output() {
            Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout)
                .lines()
                .map(|l| l.trim().to_string())
                .filter(|l| !l.is_empty())
                .collect::<Vec<String>>(),
            _ => Vec::new(),
        };
        if self.selected_avd.is_empty() || !avds.contains(&self.selected_avd) {
            self.selected_avd = avds.first().cloned().unwrap_or_default();
        }
        self.android_avds = avds;
        self.android_avds_loaded = true;
    }

    /// Create a starter canvas spec on disk under `.agent/canvases`.
    pub fn create_canvas(&mut self) -> Result<String, String> {
        if !self.has_workspace {
            return Err("No folder open".to_string());
        }
        let dir = self.workspace_root.join(".agent").join("canvases");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let now = chrono::Local::now().timestamp_millis();
        let id = format!("canvas-{now}");
        let spec = CanvasSpec {
            id: id.clone(),
            title: "Untitled canvas".to_string(),
            subtitle: Some("Created in the Canvases panel".to_string()),
            updated_at: now,
            blocks: vec![CanvasBlock::Markdown {
                content: "# Untitled canvas\n\nEdit .agent/canvases/ for the source of truth."
                    .to_string(),
            }],
        };
        let json = serde_json::to_string_pretty(&spec).map_err(|e| e.to_string())?;
        std::fs::write(dir.join(format!("{id}.canvas.json")), json).map_err(|e| e.to_string())?;
        self.canvases = load_canvases(&self.workspace_root);
        Ok(id)
    }

    /// Whether a `.cursorrules` file currently exists in the workspace root.
    pub fn cursorrules_exists(&self) -> bool {
        self.has_workspace && self.workspace_root.join(".cursorrules").is_file()
    }

    /// Persist the current steering rules to `.cursorrules` in the workspace root.
    pub fn save_global_rules(&mut self) -> Result<(), String> {
        if !self.has_workspace {
            return Err("No folder open".to_string());
        }
        std::fs::write(self.workspace_root.join(".cursorrules"), &self.global_rules)
            .map_err(|e| e.to_string())
    }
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
