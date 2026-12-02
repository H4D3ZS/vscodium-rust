use super::*;

#[test]
fn test_state_split_editor() {
    let mut state = HadesNativeState::new();
    state.editor.tabs.push(OpenTab::new(
        "main.rs".into(),
        "main.rs".into(),
        "fn main() {}".into(),
    ));
    state.editor.active_idx = Some(0);

    assert!(!state.editor.is_split);
    assert_eq!(state.editor.active_pane, 0);

    // Split editor (Ctrl+\)
    state.split_editor();
    assert!(state.editor.is_split);
    assert_eq!(state.editor.active_pane, 1);
    assert_eq!(state.editor.secondary_tabs.len(), 1);
    assert_eq!(state.editor.secondary_tabs[0].title, "main.rs");
    assert_eq!(state.editor.active_secondary_idx, Some(0));

    // Active tab should point to secondary tab while in pane 1
    assert_eq!(state.active_tab().unwrap().title, "main.rs");

    // Focus pane 0 (Ctrl+1)
    state.focus_pane(0);
    assert_eq!(state.editor.active_pane, 0);
    assert_eq!(state.active_tab().unwrap().title, "main.rs");

    // Focus pane 1 (Ctrl+2)
    state.focus_pane(1);
    assert_eq!(state.editor.active_pane, 1);

    // Toggle split orientation
    assert!(!state.editor.split_horizontal);
    state.split_editor(); // already split -> toggles orientation
    assert!(state.editor.split_horizontal);

    // Close secondary tab collapses split back to single editor
    state.close_secondary_tab(0);
    assert!(!state.editor.is_split);
    assert_eq!(state.editor.active_pane, 0);
    assert!(state.editor.secondary_tabs.is_empty());
}

#[test]
fn test_state_multi_cursor_and_word_highlight() {
    let mut state = HadesNativeState::new();
    state.editor.tabs.push(OpenTab::new(
        "test.rs".into(),
        "test.rs".into(),
        "let apple = 1;\nlet orange = apple + 2;\nlet total = apple;".into(),
    ));
    let tab_idx = state.editor.tabs.len() - 1;
    state.editor.active_idx = Some(tab_idx);

    // Word occurrence highlights toggle
    assert!(state.lang.multi_cursor.highlight_occurrences);
    state.toggle_word_highlight();
    assert!(!state.lang.multi_cursor.highlight_occurrences);
    state.toggle_word_highlight();
    assert!(state.lang.multi_cursor.highlight_occurrences);

    // Put cursor inside 'apple' on line 0
    if let Some(tab) = state.active_tab_mut() {
        tab.model.set_cursor(0, 6);
    }

    // Add next occurrence (Ctrl+D): 1st selects 'apple'
    assert!(state.add_next_occurrence());
    // 2nd adds 'apple' on line 1
    assert!(state.add_next_occurrence());
    assert_eq!(state.active_tab().unwrap().model.cursors.secondary.len(), 1);

    // 3rd adds 'apple' on line 2
    assert!(state.add_next_occurrence());
    assert_eq!(state.active_tab().unwrap().model.cursors.secondary.len(), 2);

    // Cursor undo (Ctrl+U)
    assert!(state.cursor_undo());
    assert_eq!(state.active_tab().unwrap().model.cursors.secondary.len(), 1);

    // Clear secondary cursors
    if let Some(tab) = state.active_tab_mut() {
        tab.clear_secondary_cursors();
    }
    assert_eq!(state.active_tab().unwrap().model.cursors.secondary.len(), 0);

    // Select all occurrences (Ctrl+Shift+L)
    if let Some(tab) = state.active_tab_mut() {
        tab.model.set_cursor(0, 6);
    }
    let count = state.select_all_occurrences();
    assert_eq!(count, 3);
    assert_eq!(
        state
            .active_tab()
            .unwrap()
            .model
            .cursors
            .all_selections()
            .len(),
        3
    );
}

#[test]
fn test_state_output_channel_logging() {
    let mut state = HadesNativeState::new();
    state.log_output("Tasks", "Building workspace crate...");
    state.log_output("Tasks", "Build succeeded with zero errors.");

    state.output.active_channel = "Tasks".to_string();
    let lines = state.output.active_lines();
    assert!(lines
        .iter()
        .any(|l| l.contains("Building workspace crate...")));
    assert!(lines
        .iter()
        .any(|l| l.contains("Build succeeded with zero errors.")));

    // Clear channel
    state.output.clear_active();
    assert!(state.output.active_lines().is_empty());
}

#[test]
fn test_state_debug_breakpoints_and_watch() {
    let mut state = HadesNativeState::new();
    let file = "src-native/src/main.rs";

    // Toggle breakpoint
    let added = state.debug.toggle_breakpoint(file, 200);
    assert!(added);
    assert!(state.debug.has_breakpoint_at(file, 200));

    // Toggle off
    let added_again = state.debug.toggle_breakpoint(file, 200);
    assert!(!added_again);
    assert!(!state.debug.has_breakpoint_at(file, 200));

    // Watch expressions
    state.debug.add_watch("state.editor.active_pane");
    assert_eq!(
        state.debug.watch_expressions.last().unwrap().expression,
        "state.editor.active_pane"
    );
    let initial_len = state.debug.watch_expressions.len();
    state.debug.remove_watch(initial_len - 1);
    assert_eq!(state.debug.watch_expressions.len(), initial_len - 1);
}

#[test]
fn test_state_problems_aggregation() {
    let mut state = HadesNativeState::new();
    state.editor.tabs.push(OpenTab::new(
        "src/example.rs".into(),
        "example.rs".into(),
        "fn main() { let x = 5; }".into(),
    ));
    let tab_idx = state.editor.tabs.len() - 1;
    state.editor.tabs[tab_idx].model.diagnostics.push(
        crate::editor::engine::decorations::DiagnosticMarker {
            row: 0,
            start_col: 17,
            end_col: 18,
            severity: crate::editor::engine::decorations::DiagnosticSeverity::Warning,
            message: "unused variable: `x`".to_string(),
            source: "rust-analyzer".to_string(),
        },
    );

    let diags = crate::panels::problems::collect_all_diagnostics(&state);
    assert!(diags
        .iter()
        .any(|d| d.message.contains("unused variable: `x`")));
}

#[test]
fn test_test_explorer_lifecycle() {
    use crate::panels::test_explorer::{TestCase, TestStatus, TestSuite};

    let mut state = HadesNativeState::new();
    assert!(state.test_explorer.suites.is_empty());

    state.test_explorer.apply_suites(vec![TestSuite {
        file: "src/lib.rs".to_string(),
        relative_path: "lib.rs".to_string(),
        collapsed: false,
        tests: vec![
            TestCase {
                id: "a".to_string(),
                name: "test_a".to_string(),
                file: "src/lib.rs".to_string(),
                line: 1,
                status: TestStatus::Passed,
                duration_ms: Some(1),
            },
            TestCase {
                id: "b".to_string(),
                name: "test_b".to_string(),
                file: "src/lib.rs".to_string(),
                line: 9,
                status: TestStatus::Failed,
                duration_ms: Some(2),
            },
        ],
    }]);

    assert_eq!(state.test_explorer.suites.len(), 1);
    assert_eq!(state.test_explorer.total_passed, 1);
    assert_eq!(state.test_explorer.total_failed, 1);
}

#[test]
fn test_workspace_trust_and_permission_lifecycle() {
    let mut state = HadesNativeState::new();
    assert!(state.workspace.trusted);
    assert!(!state.workspace.trust_dismissed);
    assert!(state.pending_tool_permission.is_none());

    // Revoke trust
    state.workspace.trusted = false;
    assert!(!state.workspace.trusted);

    // Trust folder
    state.trust_workspace();
    assert!(state.workspace.trusted);
    assert!(state.workspace.trust_dismissed);

    // Tool permission request in non-YOLO mode
    state.chat.yolo = false;
    state.request_tool_permission(
        "req_1".to_string(),
        "run_command".to_string(),
        "cargo build".to_string(),
        "dangerous".to_string(),
    );
    assert!(state.pending_tool_permission.is_some());
    assert_eq!(
        state.pending_tool_permission.as_ref().unwrap().tool,
        "run_command"
    );

    // Allow permission
    state.respond_tool_permission("req_1", true);
    assert!(state.pending_tool_permission.is_none());
    assert!(state.status_message.contains("permitted"));
}

#[test]
fn test_markdown_preview_state_toggle() {
    let mut state = HadesNativeState::new();
    assert!(!state.markdown_preview.is_open);

    state.toggle_markdown_preview();
    assert!(state.markdown_preview.is_open);

    state.toggle_markdown_preview();
    assert!(!state.markdown_preview.is_open);
}

#[test]
fn test_run_configs_state_lifecycle() {
    let mut state = HadesNativeState::new();
    let directory = tempfile::tempdir().unwrap();
    let native = directory.path().join("src-native");
    std::fs::create_dir(&native).unwrap();
    std::fs::write(
        native.join("Cargo.toml"),
        "[package]\nname = \"vscodium-rust\"",
    )
    .unwrap();
    state.run_configs.reload(directory.path());
    assert!(!state.run_configs.tasks.is_empty());
    assert!(!state.run_configs.launch_configs.is_empty());

    let initial_selected = state.run_configs.selected_launch_config();
    assert!(initial_selected.is_some());

    // Cycle through launch configurations
    let count = state.run_configs.launch_configs.len();
    state.run_configs.selected_launch_index = (state.run_configs.selected_launch_index + 1) % count;
    assert!(state.run_configs.selected_launch_config().is_some());

    // Collapse toggles
    assert!(!state.run_configs.is_tasks_collapsed);
    state.run_configs.is_tasks_collapsed = true;
    assert!(state.run_configs.is_tasks_collapsed);

    // Status recording
    state.run_configs.last_status = Some(("build".to_string(), true, "ok".to_string()));
    assert_eq!(state.run_configs.last_status.as_ref().unwrap().0, "build");
}

/// Asserts the host port scan returns at least one listening port, which
/// is a fact about the machine, not the code — it is empty in a sandbox or
/// a container. Run with `cargo test -- --ignored` where a scan works.
#[test]
#[ignore = "requires a host port scan that returns at least one listening port"]
fn test_ports_state_and_bottom_tab_lifecycle() {
    let mut state = HadesNativeState::new();
    // Lazy init keeps startup fast; refresh scans listening ports
    state.ports.refresh();
    assert!(!state.ports.listening_ports.is_empty());

    // Forward a port
    let initial_forward_count = state.ports.forwarded_ports.len();
    state
        .ports
        .forward_port(9999, Some("Custom Service".to_string()));
    assert_eq!(state.ports.forwarded_ports.len(), initial_forward_count + 1);

    // Switch bottom tab to Ports
    state.set_bottom_tab(BottomPanelTab::Ports);
    assert_eq!(state.layout.bottom_tab, BottomPanelTab::Ports);
    assert_eq!(state.layout.bottom_tab.id(), "ports");

    // Remove forward
    state.ports.unforward_port(9999);
    assert_eq!(state.ports.forwarded_ports.len(), initial_forward_count);
}

#[test]
fn test_jobs_state_and_bottom_tab_lifecycle() {
    let mut state = HadesNativeState::new();
    let running_before = state.jobs.running_count();

    // Register job
    let id = state
        .jobs
        .register("Compile Shaders", "DX12 compute shaders", true);
    assert_eq!(state.jobs.running_count(), running_before + 1);

    // Switch bottom tab to Jobs
    state.set_bottom_tab(BottomPanelTab::Jobs);
    assert_eq!(state.layout.bottom_tab, BottomPanelTab::Jobs);
    assert_eq!(state.layout.bottom_tab.id(), "jobs");

    // Cancel job
    state.jobs.cancel(&id);
    assert_eq!(state.jobs.running_count(), running_before);
}

#[test]
fn test_debug_console_state_and_bottom_tab_lifecycle() {
    let mut state = HadesNativeState::new();
    state.set_bottom_tab(BottomPanelTab::DebugConsole);
    assert_eq!(state.layout.bottom_tab, BottomPanelTab::DebugConsole);
    assert_eq!(state.layout.bottom_tab.id(), "debug_console");

    let status = state.debug.session_status.clone();
    state.debug_console.evaluate("40 + 2", &status);
    assert_eq!(state.debug_console.entries.last().unwrap().content, "42");
}

#[test]
fn test_thought_process_state_lifecycle() {
    let mut state = HadesNativeState::new();
    assert!(state.chat.current_thought.is_none());

    state.set_thought("Testing AST tree", "Generate code", Some(0.92));
    assert!(state.chat.current_thought.is_some());
    let thought = state.chat.current_thought.as_ref().unwrap();
    assert_eq!(thought.logic, "Testing AST tree");
    assert_eq!(thought.action, "Generate code");
    assert_eq!(thought.confidence, Some(0.92));

    state.clear_thought();
    assert!(state.chat.current_thought.is_none());
}

#[test]
fn test_inference_health_state_lifecycle() {
    let mut state = HadesNativeState::new();
    assert!(!state.inference_health.visible);

    state.toggle_inference_health();
    assert!(state.inference_health.visible);

    state.toggle_inference_health();
    assert!(!state.inference_health.visible);
}

#[test]
fn test_mcp_store_state_lifecycle() {
    let mut state = HadesNativeState::new();
    assert_eq!(state.mcp_store.view, crate::panels::McpStoreView::Store);
    assert!(!state.mcp_store.catalog.is_empty());

    state.mcp_store.view = crate::panels::McpStoreView::Manage;
    assert_eq!(state.mcp_store.view, crate::panels::McpStoreView::Manage);

    // Servers come only from disk config or explicit installs, never seeds.
    let before = state.mcp_store.installed_servers.len();
    let fs_entry = state
        .mcp_store
        .catalog
        .iter()
        .find(|e| e.name == "Filesystem")
        .unwrap()
        .clone();
    state
        .mcp_store
        .install_entry(&fs_entry, std::collections::BTreeMap::new());
    assert!(state.mcp_store.is_installed("filesystem"));
    assert_eq!(state.mcp_store.installed_servers.len(), before + 1);
}
