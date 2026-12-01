//! `HadesAppView::execute_input_box`: commits the modal input box (New File,
//! New Folder, Rename, Save As, Custom). Split out of app.rs to keep it small;
//! one helper per mode keeps each under the length limit.

use crate::ui;
use crate::HadesAppView;
use gpui_kit::*;

impl HadesAppView {
    pub fn execute_input_box(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let trimmed = self.input_box.value.trim().to_string();
        if trimmed.is_empty() {
            self.input_box.close();
            return;
        }
        match self.input_box.mode {
            ui::InputBoxMode::NewFile => self.exec_new_file(&trimmed, window, cx),
            ui::InputBoxMode::SaveAs => self.exec_save_as(&trimmed),
            ui::InputBoxMode::NewFolder => self.exec_new_folder(&trimmed),
            ui::InputBoxMode::Rename => self.exec_rename(&trimmed),
            ui::InputBoxMode::Custom => self.input_box.close(),
        }
    }

    fn exec_new_file(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let base = self
            .input_box
            .target_dir
            .clone()
            .unwrap_or_else(|| self.state.workspace_or_home());
        let resolved = base.join(name);
        if resolved.exists() {
            self.input_box.error = Some("File or folder already exists".to_string());
            return;
        }
        if let Some(parent) = resolved.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if std::fs::write(&resolved, "").is_ok() {
            self.state.refresh_file_tree();
            let path_str = resolved.to_string_lossy().to_string();
            self.open_file(&path_str, window, cx);
            self.state
                .toast_manager
                .push_info(&format!("Created file: {name}"));
        } else {
            self.state
                .toast_manager
                .push_error(&format!("Failed to create file: {name}"));
        }
        self.input_box.close();
    }

    fn exec_save_as(&mut self, name: &str) {
        let dir = self.input_box.target_dir.clone();
        match self.state.save_untitled_as(name, dir) {
            Ok(msg) => self.state.toast_manager.push_success(&msg),
            Err(e) => {
                self.input_box.error = Some(e);
                return;
            }
        }
        self.input_box.close();
    }

    fn exec_new_folder(&mut self, name: &str) {
        let base = self
            .input_box
            .target_dir
            .clone()
            .unwrap_or_else(|| self.state.workspace_or_home());
        let resolved = base.join(name);
        if resolved.exists() {
            self.input_box.error = Some("Folder already exists".to_string());
            return;
        }
        if std::fs::create_dir_all(&resolved).is_ok() {
            self.state.refresh_file_tree();
            self.state
                .toast_manager
                .push_info(&format!("Created folder: {name}"));
        } else {
            self.state
                .toast_manager
                .push_error(&format!("Failed to create folder: {name}"));
        }
        self.input_box.close();
    }

    fn exec_rename(&mut self, name: &str) {
        let Some(target) = self.input_box.target_path.clone() else {
            self.input_box.close();
            return;
        };
        let parent = target.parent().unwrap_or(&self.state.workspace.root);
        let new_path = parent.join(name);
        if new_path != target && new_path.exists() {
            self.input_box.error = Some("Target already exists".to_string());
            return;
        }
        if std::fs::rename(&target, &new_path).is_ok() {
            let (old_str, new_str) = (
                target.to_string_lossy().to_string(),
                new_path.to_string_lossy().to_string(),
            );
            for tab in self
                .state
                .editor
                .tabs
                .iter_mut()
                .chain(self.state.editor.secondary_tabs.iter_mut())
            {
                if tab.path == old_str {
                    tab.path = new_str.clone();
                    tab.title = name.to_string();
                }
            }
            self.state.refresh_file_tree();
            self.state.save_session();
            self.state
                .toast_manager
                .push_info(&format!("Renamed to: {name}"));
        } else {
            self.state
                .toast_manager
                .push_error(&format!("Failed to rename `{name}`"));
        }
        self.input_box.close();
    }
}
