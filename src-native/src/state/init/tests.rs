use super::*;

#[test]
fn bare_launch_ignores_the_saved_workbench_layout() {
    let fixture = tempfile::tempdir().unwrap();
    let config = fixture.path().join("config");
    let folder = fixture.path().join("old-project");
    std::fs::create_dir(&folder).unwrap();
    let file = folder.join("saved.txt");
    std::fs::write(&file, "previous editor tab").unwrap();

    let mut previous = HadesNativeState::startup(Some(file), Some(config.clone()));
    previous.layout.activity = ActivityTab::SourceControl;
    previous.layout.bottom_open = true;
    previous.layout.right_open = true;
    previous.save_session();

    let saved = std::fs::read(config.join("session.json")).unwrap();
    let fresh = HadesNativeState::startup(None, Some(config.clone()));
    assert!(!fresh.workspace.is_open);
    assert!(fresh.workspace.root.as_os_str().is_empty());
    assert!(fresh.editor.tabs.is_empty());
    assert!(fresh.editor.secondary_tabs.is_empty());
    assert!(fresh.terminal.sessions.is_empty());
    assert!(fresh.run_configs.tasks.is_empty());
    assert!(fresh.canvases.is_empty());
    assert_eq!(fresh.layout.activity, ActivityTab::Explorer);
    assert_eq!(fresh.layout.focused, FocusedPanel::Editor);
    assert!(!fresh.layout.bottom_open);
    assert!(!fresh.layout.right_open);
    assert_eq!(std::fs::read(config.join("session.json")).unwrap(), saved);

    let reopened = HadesNativeState::startup(Some(folder.clone()), Some(config));
    assert_eq!(reopened.workspace.root, folder);
    assert_eq!(reopened.active_tab().unwrap().title, "saved.txt");
}

#[test]
fn explicit_launch_uses_its_target_instead_of_another_projects_session() {
    let fixture = tempfile::tempdir().unwrap();
    let config = fixture.path().join("config");
    let old = fixture.path().join("old");
    let new = fixture.path().join("new");
    std::fs::create_dir(&old).unwrap();
    std::fs::create_dir_all(new.join("src-native/src")).unwrap();
    let main = new.join("src-native/src/main.rs");
    std::fs::write(&main, "fn main() {}").unwrap();
    let previous = HadesNativeState::startup(Some(old), Some(config.clone()));
    previous.save_session();

    let folder = HadesNativeState::startup(Some(new.clone()), Some(config.clone()));
    assert_eq!(folder.workspace.root, new);
    assert!(folder.editor.tabs.is_empty());

    let file = HadesNativeState::startup(Some(main.clone()), Some(config));
    assert_eq!(file.workspace.root, main.parent().unwrap());
    assert_eq!(file.editor.tabs.len(), 1);
    assert_eq!(Path::new(&file.active_tab().unwrap().path), main);
}
