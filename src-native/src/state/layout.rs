use super::*;

impl HadesNativeState {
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
}
