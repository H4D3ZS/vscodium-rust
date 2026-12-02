use super::{Command, CommandRegistry};
use crate::ui::icons::IconName;
use std::io::{self, Write};
use std::path::Path;
use std::sync::Arc;

pub(super) fn register(registry: &mut CommandRegistry) {
    registry.register(Command {
        id: "EditorConfig.generate",
        title: "EditorConfig: Generate .editorconfig",
        category: "File",
        shortcut: None,
        icon: IconName::FileCode,
        handler: Arc::new(|view, window, cx| {
            if !view.state.workspace.is_open {
                view.state
                    .toast_manager
                    .push_warning("Open a workspace to generate .editorconfig");
                cx.notify();
                return;
            }

            let Ok(root) = view.state.workspace.root.canonicalize() else {
                view.state
                    .toast_manager
                    .push_warning("The workspace folder is unavailable");
                cx.notify();
                return;
            };
            let path = root.join(".editorconfig");
            let (spaces, width) = view
                .state
                .active_tab()
                .map_or((true, view.state.settings.tab_size), |tab| {
                    (tab.model.insert_spaces(), tab.model.tab_size)
                });
            match write_config(&path, spaces, width) {
                Ok(()) => {
                    view.state.refresh_file_tree();
                    if let Some(path) = path.to_str() {
                        view.open_file(path, window, cx);
                    }
                }
                Err(error) => view
                    .state
                    .toast_manager
                    .push_warning(&format!("Could not create .editorconfig: {error}")),
            }
            cx.notify();
        }),
    });
}

fn write_config(path: &Path, spaces: bool, width: usize) -> io::Result<()> {
    let mut file = std::fs::File::create_new(path)?;
    let style = if spaces { "space" } else { "tab" };
    writeln!(
        file,
        "root = true\n\n[*]\nindent_style = {style}\nindent_size = {width}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_preserves_existing_configuration() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".editorconfig");
        write_config(&path, false, 2).unwrap();
        assert_eq!(
            write_config(&path, true, 4).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        let config =
            crate::editor::editorconfig::EditorConfig::for_file(&dir.path().join("main.rs"));
        assert_eq!(config.insert_spaces, Some(false));
        assert_eq!(config.indentation_width(4), 2);
    }
}
