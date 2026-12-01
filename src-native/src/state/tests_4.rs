use super::*;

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
    assert_eq!(state.editor.tabs.len(), 1);
    assert_eq!(state.editor.tabs[0].title, "alpha.rs");
    state.save_session();

    // Verify that Workspace A dedicated session file was created
    let ws_a_file = state.workspace_session_file(&ws_a);
    assert!(ws_a_file.exists(), "workspace A session file must exist");

    // 2. Switch to Workspace B and open beta.rs
    state.open_workspace(ws_b.clone());
    assert_eq!(
        state.editor.tabs.len(),
        0,
        "new workspace B starts clean before opening files"
    );
    state.open_file(&file_b.to_string_lossy());
    assert_eq!(state.editor.tabs.len(), 1);
    assert_eq!(state.editor.tabs[0].title, "beta.rs");
    state.save_session();

    let ws_b_file = state.workspace_session_file(&ws_b);
    assert!(ws_b_file.exists(), "workspace B session file must exist");

    // 3. Switch back to Workspace A: state must be seamlessly restored like VS Code!
    state.open_workspace(ws_a.clone());
    assert_eq!(
        state.editor.tabs.len(),
        1,
        "workspace A tabs must be restored"
    );
    assert_eq!(state.editor.tabs[0].title, "alpha.rs");
    assert_eq!(state.active_tab().unwrap().content(), "fn alpha() {}");

    // 4. Switch back to Workspace B: beta.rs must be restored!
    state.open_workspace(ws_b.clone());
    assert_eq!(
        state.editor.tabs.len(),
        1,
        "workspace B tabs must be restored"
    );
    assert_eq!(state.editor.tabs[0].title, "beta.rs");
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
    assert_eq!(
        state.editor.tabs[0].content(),
        "const VERSION: &str = \"1.0.0\";"
    );

    // Simulate external editor or git checkout changing the file on disk
    let _ = std::fs::write(&test_file, "const VERSION: &str = \"2.0.0\";");

    // Reload workspace (workbench.action.reloadWindow)
    state.reload_workspace();
    assert_eq!(
        state.editor.tabs[0].content(),
        "const VERSION: &str = \"2.0.0\";"
    );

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

    assert!(state.workspace.is_open);
    assert!(
        state.workspace.tree.is_empty(),
        "newly opened empty folder has empty file tree"
    );

    // Create folder
    state.create_new_folder("src");
    assert!(ws.join("src").is_dir());
    assert_eq!(state.workspace.tree.len(), 1);
    assert_eq!(state.workspace.tree[0].name, "src");

    // Create file inside folder
    state.create_new_file("src/main.rs");
    assert!(ws.join("src").join("main.rs").is_file());
    assert_eq!(state.editor.tabs.len(), 1);
    assert_eq!(state.editor.tabs[0].title, "main.rs");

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
    assert!(state.workspace.is_open);
    assert_eq!(state.editor.tabs.len(), 1);
    assert_eq!(state.editor.tabs[0].title, "main.rs");
    assert!(state.workspace.is_reloading);

    // Reset reload flag to simulate transition end
    state.workspace.is_reloading = false;

    // Close workspace
    state.close_workspace();
    assert!(!state.workspace.is_open);
    assert_eq!(state.workspace.root, std::path::PathBuf::default());
    assert!(state.workspace.tree.is_empty());
    assert!(state.editor.tabs.is_empty());
    assert!(state.workspace.is_reloading);

    // Re-open workspace and verify session persistence
    state.open_workspace(ws.clone());
    assert!(state.workspace.is_open);
    assert_eq!(state.editor.tabs.len(), 1);
    assert_eq!(state.editor.tabs[0].title, "main.rs");

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn untitled_buffer_is_in_memory_and_extensionless_until_saved() {
    let mut state = HadesNativeState::new();
    state.open_untitled();
    let tab = state.active_tab().expect("untitled tab open");
    assert_eq!(tab.title, "untitled-1");
    assert!(tab.is_untitled());
    assert!(tab.path.starts_with("untitled://"));
    assert!(!std::path::Path::new(&tab.path).exists());
    state.open_untitled();
    assert_eq!(state.active_tab().unwrap().title, "untitled-2");
}

#[test]
fn saving_untitled_repoints_to_real_file_with_chosen_extension() {
    let base = std::env::temp_dir().join(format!(
        "vscodium_untitled_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let _ = std::fs::create_dir_all(&base);
    let mut state = HadesNativeState::new();
    state.open_workspace(base.clone());
    state.open_untitled();
    state.active_tab_mut().unwrap().model.insert_text("hello");
    let target = base.join("notes.md");
    let body = state.active_tab_mut().unwrap().model.content();
    std::fs::write(&target, &body).unwrap();
    state.repoint_active_tab(&target.to_string_lossy(), "notes.md");
    let tab = state.active_tab().unwrap();
    assert!(!tab.is_untitled());
    assert_eq!(tab.title, "notes.md");
    assert_eq!(tab.language(), "markdown");
    let _ = std::fs::remove_dir_all(&base);
}
