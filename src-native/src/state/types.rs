use super::*;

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
    #[serde(default = "default_show_welcome")]
    pub auto_mode_taint_guard: bool,
    #[serde(default = "default_require_plan_approval")]
    pub require_plan_approval: bool,
    #[serde(default)]
    pub apex_engine_models: std::collections::HashMap<String, String>,
    #[serde(default = "default_show_welcome")]
    pub show_welcome_on_startup: bool,
    #[serde(default)]
    pub advanced_mode: bool,
}

pub(crate) fn default_show_welcome() -> bool {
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
    /// Craft panel: address to study, and what to build.
    CraftUrl,
    CraftGoal,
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
    /// Filter box of the Reverse Engineering panel.
    ReFilter,
    /// Debugger fields, typed through `crate::debug::input`.
    DebugWatch,
    DebugConsole,
    DebugCondition,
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
    let s = if cfg!(windows) {
        "PowerShell"
    } else if cfg!(target_os = "macos") {
        "zsh"
    } else {
        "bash"
    };
    s.to_string()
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
            auto_mode_taint_guard: true,
            require_plan_approval: default_require_plan_approval(),
            apex_engine_models: std::collections::HashMap::new(),
            show_welcome_on_startup: default_show_welcome(),
            advanced_mode: false,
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
        self.extend_output(std::iter::once((text, is_stderr)));
    }

    pub(crate) fn extend_output(&mut self, lines: impl IntoIterator<Item = (String, bool)>) {
        self.output.extend(lines);
        let overflow = self.output.len().saturating_sub(1000);
        if overflow > 0 {
            self.output.drain(0..overflow);
        }
    }
}
