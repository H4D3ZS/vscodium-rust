use super::*;

#[derive(Clone)]
pub struct LayoutState {
    // Layout visibility toggles
    pub left_open: bool,
    pub right_open: bool,
    pub iphone_open: bool,
    pub bottom_open: bool,
    // Active tab selectors
    pub activity: ActivityTab,
    pub right_tab: RightSidebarTab,
    pub bottom_tab: BottomPanelTab,
    pub emulator_subtab: EmulatorSubTab,
    pub focused: FocusedPanel,
    // Panel Dimensions & Splitter Resizing
    pub sidebar_width: f32,
    pub right_sidebar_width: f32,
    pub iphone_width: f32,
    pub bottom_height: f32,
    pub resizing_sidebar: bool,
    pub resizing_right: bool,
    pub resizing_iphone: bool,
    pub resizing_bottom: bool,
    /// Last observed window width (set each render), for responsive clamping.
    pub last_window_w: f32,
}

impl LayoutState {
    /// Visible left/right sidebar widths clamped so the editor keeps at least
    /// `MIN_EDITOR` px. On a narrow window the two sidebars shrink
    /// proportionally (the iphone mirror keeps its aspect-constrained width),
    /// then spring back to the stored widths when the window grows again.
    pub fn effective_widths(&self, window_w: f32) -> (f32, f32) {
        const ACTIVITY: f32 = 48.0;
        const MIN_EDITOR: f32 = 420.0;
        let left = if self.left_open {
            self.sidebar_width
        } else {
            0.0
        };
        let right = if self.right_open {
            self.right_sidebar_width
        } else {
            0.0
        };
        let iphone = if self.iphone_open {
            self.iphone_width + 5.0
        } else {
            0.0
        };
        let avail = (window_w - ACTIVITY - iphone - MIN_EDITOR).max(0.0);
        let want = left + right;
        if want <= avail || want <= 0.0 {
            return (left, right);
        }
        let scale = avail / want;
        (left * scale, right * scale)
    }
}

impl HadesNativeState {
    pub fn set_activity(&mut self, tab: ActivityTab) {
        if tab == ActivityTab::Settings {
            self.open_settings_tab();
            return;
        }
        if self.layout.activity == tab {
            self.layout.left_open = !self.layout.left_open;
        } else {
            self.layout.activity = tab;
            self.layout.left_open = true;
        }
        self.save_session();
    }

    pub fn toggle_left_sidebar(&mut self) {
        self.layout.left_open = !self.layout.left_open;
        self.save_session();
    }

    pub fn toggle_right_sidebar(&mut self) {
        self.layout.right_open = !self.layout.right_open;
        self.save_session();
    }

    pub fn toggle_iphone_preview(&mut self) {
        self.layout.iphone_open = !self.layout.iphone_open;
        if self.layout.iphone_open {
            let udid = std::env::var("IPHONE_UDID").unwrap_or_else(|_| "auto".to_string());
            crate::panels::daemon_supervisor::start_auto_daemon_supervisor(udid);
        }
        self.save_session();
    }

    pub fn toggle_dual_sidebar(&mut self) {
        // If either is closed, open both. If both are open, close both.
        if self.layout.right_open && self.layout.iphone_open {
            self.layout.right_open = false;
            self.layout.iphone_open = false;
        } else {
            self.layout.right_open = true;
            self.layout.iphone_open = true;
            let udid = std::env::var("IPHONE_UDID").unwrap_or_else(|_| "auto".to_string());
            crate::panels::daemon_supervisor::start_auto_daemon_supervisor(udid);
        }
        self.save_session();
    }

    pub fn toggle_bottom_panel(&mut self) {
        self.layout.bottom_open = !self.layout.bottom_open;
        self.save_session();
    }

    pub fn resize_sidebar(&mut self, delta: f32) {
        self.layout.sidebar_width = (self.layout.sidebar_width + delta).clamp(160.0, 600.0);
    }

    pub fn resize_right_sidebar(&mut self, delta: f32) {
        self.layout.right_sidebar_width =
            (self.layout.right_sidebar_width + delta).clamp(220.0, 700.0);
    }

    pub fn resize_bottom_panel(&mut self, delta: f32) {
        self.layout.bottom_height = (self.layout.bottom_height + delta).clamp(100.0, 600.0);
    }

    pub fn set_bottom_tab(&mut self, tab: BottomPanelTab) {
        self.layout.bottom_tab = tab;
        self.layout.bottom_open = true;
    }

    /// Stream log lines into the native multi-channel output panel
    pub fn log_output(&mut self, channel: &str, line: impl Into<String>) {
        self.output.log(channel, line);
    }
}

impl Default for LayoutState {
    fn default() -> Self {
        Self {
            left_open: true,
            right_open: true,
            iphone_open: false,
            bottom_open: false,
            activity: ActivityTab::Explorer,
            right_tab: RightSidebarTab::AgentChat,
            bottom_tab: BottomPanelTab::Terminal,
            emulator_subtab: EmulatorSubTab::Device,
            focused: FocusedPanel::Editor,
            sidebar_width: 248.0,
            right_sidebar_width: 320.0,
            iphone_width: 390.0,
            bottom_height: 240.0,
            resizing_sidebar: false,
            resizing_right: false,
            resizing_iphone: false,
            resizing_bottom: false,
            last_window_w: 1280.0,
        }
    }
}
