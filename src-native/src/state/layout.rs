use super::*;

#[derive(Clone)]
pub struct LayoutState {
    // Layout visibility toggles
    pub(crate) left_open: bool,
    pub(crate) right_open: bool,
    pub(crate) iphone_open: bool,
    pub(crate) bottom_open: bool,
    // Active tab selectors
    pub(crate) activity: ActivityTab,
    pub(crate) right_tab: RightSidebarTab,
    pub(crate) bottom_tab: BottomPanelTab,
    pub(crate) emulator_subtab: EmulatorSubTab,
    pub(crate) focused: FocusedPanel,
    // Panel Dimensions & Splitter Resizing
    pub(crate) sidebar_width: f32,
    pub(crate) right_sidebar_width: f32,
    pub(crate) iphone_width: f32,
    pub(crate) bottom_height: f32,
    pub(crate) resizing_sidebar: bool,
    pub(crate) resizing_right: bool,
    pub(crate) resizing_iphone: bool,
    pub(crate) resizing_bottom: bool,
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
        self.layout.right_sidebar_width = (self.layout.right_sidebar_width + delta).clamp(220.0, 700.0);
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
