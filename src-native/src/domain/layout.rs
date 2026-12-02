use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActivityTab {
    Explorer,
    AiChat,
    Search,
    SourceControl,
    Debug,
    Extensions,
    Terminal,
    Canvases,
    ApexSecurity,
    IosMirror,
    PyTorchStudio,
    VisionGrounding,
    ExternalBrowser,
    /// Remote development over SSH.
    Remote,
    /// Disk-usage treemap of the workspace.
    DiskMap,
    /// Prompt → app via the build bridge.
    BuildStudio,
    /// Test Explorer.
    Tests,
    /// MCP server catalog.
    McpStore,
    /// Symbol outline for the active file.
    Outline,
    /// Keybinding editor.
    Keybindings,
    /// Freehand whiteboard.
    Whiteboard,
    /// Computer Use: arm, disarm, and watch what the agent does to the machine.
    ComputerUse,
    /// Scheduled agent runs.
    Automations,
    Settings,
}

impl ActivityTab {
    pub fn id(&self) -> &'static str {
        match self {
            ActivityTab::Explorer => "explorer",
            ActivityTab::AiChat => "aichat",
            ActivityTab::Search => "search",
            ActivityTab::SourceControl => "scm",
            ActivityTab::Debug => "debug",
            ActivityTab::Extensions => "extensions",
            ActivityTab::Terminal => "terminal",
            ActivityTab::Canvases => "canvases",
            ActivityTab::ApexSecurity => "apex",
            ActivityTab::IosMirror => "mobile",
            ActivityTab::PyTorchStudio => "pytorch",
            ActivityTab::VisionGrounding => "vision",
            ActivityTab::ExternalBrowser => "browser",
            ActivityTab::Remote => "remote",
            ActivityTab::DiskMap => "treemap",
            ActivityTab::BuildStudio => "build_studio",
            ActivityTab::Tests => "test_explorer",
            ActivityTab::McpStore => "mcp_store",
            ActivityTab::Outline => "outline",
            ActivityTab::Keybindings => "keybindings",
            ActivityTab::Whiteboard => "whiteboard",
            ActivityTab::ComputerUse => "computer_use",
            ActivityTab::Automations => "automations",
            ActivityTab::Settings => "settings",
        }
    }

    /// The VS Code-minimal set shown when `advanced_mode` is off; everything
    /// else is revealed by the "Explore more" toggle.
    pub fn is_core(self) -> bool {
        matches!(
            self,
            ActivityTab::Explorer
                | ActivityTab::Search
                | ActivityTab::SourceControl
                | ActivityTab::Debug
                | ActivityTab::Extensions
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RightSidebarTab {
    AgentChat,
    AgentStudio,
    Specs,
    Rules,
    Kortex,
    Mobile,
    History,
    VectorSearch,
    /// What the model actually did, step by step.
    Trajectory,
    /// Study a website and have an agent build your own version.
    Craft,
}

impl RightSidebarTab {
    pub fn id(&self) -> &'static str {
        match self {
            RightSidebarTab::AgentChat => "chat",
            RightSidebarTab::AgentStudio => "studio",
            RightSidebarTab::Specs => "specs",
            RightSidebarTab::Rules => "rules",
            RightSidebarTab::Kortex => "kortex",
            RightSidebarTab::Mobile => "mobile",
            RightSidebarTab::History => "history",
            RightSidebarTab::VectorSearch => "vector_search",
            RightSidebarTab::Trajectory => "trajectory",
            RightSidebarTab::Craft => "craft",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[derive(Default)]
pub enum EmulatorSubTab {
    Android,
    IPhone,
    /// Real iOS guest via vphone-cli (Virtualization.framework, Apple Silicon).
    Vphone,
    #[default]
    Device,
    Security,
    Toolchain,
    Gradle,
    /// Cross-platform build/run (Flutter, React Native, …).
    Build,
}


impl RightSidebarTab {
    pub fn title(&self) -> &'static str {
        match self {
            RightSidebarTab::AgentChat => "Chat",
            RightSidebarTab::AgentStudio => "Studio",
            RightSidebarTab::Specs => "Specs",
            RightSidebarTab::Rules => "Rules",
            RightSidebarTab::Kortex => "Kortex",
            RightSidebarTab::Mobile => "Mobile",
            RightSidebarTab::History => "History",
            RightSidebarTab::VectorSearch => "Vector Search",
            RightSidebarTab::Trajectory => "Trajectory",
            RightSidebarTab::Craft => "Craft",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BottomPanelTab {
    Terminal,
    Output,
    DebugConsole,
    Logcat,
    Problems,
    Ports,
    Jobs,
    /// Model edits awaiting review.
    Proposals,
    /// Raw engine → UI events.
    EngineLog,
}

impl BottomPanelTab {
    pub fn id(&self) -> &'static str {
        match self {
            BottomPanelTab::Terminal => "terminal",
            BottomPanelTab::Output => "output",
            BottomPanelTab::DebugConsole => "debug_console",
            BottomPanelTab::Logcat => "logcat",
            BottomPanelTab::Problems => "problems",
            BottomPanelTab::Ports => "ports",
            BottomPanelTab::Jobs => "jobs",
            BottomPanelTab::Proposals => "proposals",
            BottomPanelTab::EngineLog => "engine_log",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FocusedPanel {
    Editor,
    Composer,
    Terminal,
    Explorer,
    DeviceMirror,
}

#[derive(Clone, Debug)]
pub struct LayoutStore {
    pub sidebar_open: bool,
    pub sidebar_width: f32,
    pub right_sidebar_open: bool,
    pub right_sidebar_width: f32,
    pub iphone_preview_open: bool,
    pub iphone_preview_width: f32,
    pub bottom_panel_open: bool,
    pub bottom_panel_height: f32,
    pub vision_chat_enabled: bool,
    pub active_activity_tab: ActivityTab,
    pub active_right_tab: RightSidebarTab,
    pub active_bottom_tab: BottomPanelTab,
    pub focused_panel: FocusedPanel,
}

impl Default for LayoutStore {
    fn default() -> Self {
        Self {
            sidebar_open: true,
            sidebar_width: 260.0,
            right_sidebar_open: true,
            right_sidebar_width: 380.0,
            iphone_preview_open: false,
            iphone_preview_width: 390.0,
            bottom_panel_open: false,
            bottom_panel_height: 220.0,
            vision_chat_enabled: false,
            active_activity_tab: ActivityTab::Explorer,
            active_right_tab: RightSidebarTab::AgentChat,
            active_bottom_tab: BottomPanelTab::Terminal,
            focused_panel: FocusedPanel::Editor,
        }
    }
}
