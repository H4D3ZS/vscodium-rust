
pub mod acp_chat;
pub mod acp_chat_view;
pub mod agent_chat;
pub mod agent_studio;
pub mod agent_studio_cards;
pub mod apex;
pub mod browser;
pub mod build_studio;
pub mod canvases;
pub mod debug;
pub mod daemon_supervisor;
pub mod debug_console;
pub mod device_window;
pub mod diff_viewer;
pub mod engine_log;
pub mod explorer;
pub mod extensions;
pub mod extensions_native;
pub mod git_graph;
pub mod hidden_cmd;
pub mod jobs;
pub mod keybindings;
pub mod local_ai;
pub mod local_ai_view;
pub mod kortex;
pub mod live_frame;
pub mod logcat;
pub mod markdown_preview;
pub mod mcp_store;
pub mod mobile;
pub mod mobile_bridge;
pub mod hunting;
mod hunting_model;
pub mod opencyber;
pub mod openvsx;
mod opencyber_model;
pub mod outline;
pub mod output;
pub mod ports;
pub mod problems;
pub mod proc_guard;
pub mod proposals;
pub mod pytorch_studio;
pub mod registry;
pub mod remote;
pub mod right_panel_header;
pub mod rules;
pub mod run_configs;
pub mod scm;
pub mod slash;
pub mod search;
pub mod settings;
pub mod specs;
pub mod terminal;
pub mod test_explorer;
pub mod traits;
pub mod treemap;
pub mod trajectory;
pub mod vector_search;
pub mod automations;
pub mod computer_use;
pub mod craft;
pub mod whiteboard;
pub mod vision;
pub mod re;
pub mod visual;
pub mod vphone;

pub use agent_chat::{
    render_agent_chat_body, render_agent_chat_panel, AgentChatPanel, ComposerTab,
};
pub use agent_studio::{render_right_sidebar_panel, AgentStudioTab};
pub use apex::{render_apex_panel, ApexPanel, ApexSubTab};
pub use browser::{render_browser_panel, BrowserPanel, BrowserPanelState};
pub use build_studio::{render_build_studio_panel, BuildStudioFields, BuildStudioPanel};
pub use canvases::{render_canvas_view, render_canvases_panel, CanvasesPanel};
pub use debug::{render_debug_panel, DebugPanel, DebugState};
pub use debug_console::{DebugConsolePanel, DebugConsoleState};
pub use diff_viewer::{render_diff_viewer, DiffViewerState};
pub use engine_log::{render_engine_log_panel, EngineLogPanel};
pub use explorer::{render_explorer_panel, ExplorerPanel};
pub use extensions::{render_extensions_panel, ExtensionsPanel};
pub use git_graph::{render_git_graph, GitCommit, GitGraphState};
pub use jobs::{BackgroundJob, JobStatus, JobsPanel, JobsState};
pub use keybindings::{
    render_keybindings_panel, KeybindingItem, KeybindingsPanel, KeybindingsState,
};
pub use kortex::{render_kortex_panel, KortexPanel};
pub use logcat::{list_adb_devices, parse_logcat_line, LogcatEntry, LogcatPanel, LogcatState};
pub use markdown_preview::{render_markdown_preview, MarkdownPreviewState};
pub use mcp_store::{
    render_mcp_store_panel, McpCatalogCategory, McpCatalogEntry, McpServerConfig, McpStorePanel,
    McpStoreState, McpStoreView,
};
pub use mobile::{render_mobile_panel, MobilePanel};
pub use outline::{render_outline_panel, OutlinePanel, OutlineState};
pub use output::{OutputPanel, OutputState};
pub use ports::{PortsPanel, PortsState};
pub use problems::{ProblemsPanel, ProblemsState};
pub use proposals::{render_proposals_panel, EditProposal, ProposalsPanel};
pub use pytorch_studio::{render_pytorch_panel, PyTorchStudioPanel};
pub use registry::PanelRegistry;
pub use remote::{render_remote_panel, RemotePanel, RemoteState};
pub use rules::{render_rules_panel, RulesPanel};
pub use run_configs::{
    render_run_configs_section, RunConfigsState, VsCodeLaunchConfig, VsCodeTask,
};
pub use scm::{render_scm_panel, ScmPanel, ScmState};
pub use slash::{SlashAction, SlashCommand, COMMANDS as SLASH_COMMANDS};
pub use search::{render_search_panel, SearchPanel, SearchState};
pub use settings::{render_settings_panel, SettingsPanel};
pub mod security_settings;
pub use specs::{render_specs_panel, SpecsPanel};
pub use terminal::{render_terminal_panel, TerminalPanel};
pub use test_explorer::{render_test_explorer_panel, TestExplorerPanel, TestExplorerState};
pub use traits::{AuxiliaryTab, BottomPanelTab, WorkbenchPanel};
pub use trajectory::{render_trajectory_panel, TrajectoryPanel};
pub use treemap::{render_treemap_panel, TreemapPanel};
pub use vector_search::{execute_search, refresh_stats, VectorSearchPanel, VectorSearchState};
pub use vision::{render_vision_panel, VisionPanel};
pub use automations::{render_automations_panel, AutomationsPanel};
pub use computer_use::{render_computer_use_panel, ComputerUsePanel};
pub use whiteboard::{render_whiteboard_panel, WhiteboardPanel};
pub use vphone::render_vphone;

/// Cross-platform python executable name ("python" on Windows, "python3" or "python" on Unix).
pub fn resolve_python_cmd() -> &'static str {
    #[cfg(windows)]
    { "python" }
    #[cfg(not(windows))]
    {
        static BIN: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
        *BIN.get_or_init(|| {
            if std::process::Command::new("python3").arg("--version").output().is_ok() {
                "python3"
            } else {
                "python"
            }
        })
    }
}
