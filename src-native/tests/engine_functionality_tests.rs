//! Engine Functionality Comprehensive Integration Tests
//!
//! Tests the underlying engine subsystems:
//! 1. Official Hex-Rays IDA MCP server integration & catalog configuration
//! 2. SCM engine (porcelain git status & log parsing)
//! 3. Search engine (glob patterns, regex search & replace, include/exclude filters)
//! 4. Run configurations engine (JSONC stripping, var substitution, task execution)
//! 5. Ports forwarding & netstat listener scanning
//! 6. Markdown preview parsing & TOC hierarchy
//! 7. Android Logcat ThreadTime diagnostic parsing & filtering
//! 8. Git graph commit history & diff hunk parsing
//! 9. Debug console expression evaluation & command history
//! 10. Background jobs lifecycle & progress cancellation
//! 11. Keybindings command registry mapping

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use vscodium_rust::commands::CommandRegistry;
use vscodium_rust::editor::engine::lsp::{
    parse_document_symbols, parse_text_edits, parse_workspace_edit, path_to_uri, uri_to_path,
    SymbolKind,
};
use vscodium_rust::editor::vsx::VsxManager;
use vscodium_rust::panels::debug::DebugSessionStatus;
use vscodium_rust::panels::debug_console::{ConsoleEntryKind, DebugConsoleState};
use vscodium_rust::panels::git_graph::GitGraphState;
use vscodium_rust::panels::jobs::{JobStatus, JobsState};
use vscodium_rust::panels::keybindings::KeybindingsState;
use vscodium_rust::panels::logcat::{filter_matches, parse_logcat_line};
use vscodium_rust::panels::markdown_preview::{parse_markdown, MarkdownBlock};
use vscodium_rust::panels::mcp_store::{McpCatalogCategory, McpStoreState};
use vscodium_rust::panels::outline::OutlineState;
use vscodium_rust::panels::ports::{parse_netstat_output, PortsState};
use vscodium_rust::panels::run_configs::{
    build_task_command, parse_launch_json, parse_tasks_json, strip_jsonc, substitute_vars,
    VarContext, VsCodeTask,
};
use vscodium_rust::panels::scm::{
    parse_git_log_lines, parse_porcelain_status, ScmState, ScmViewTab,
};
use vscodium_rust::panels::search::{matches_pattern, SearchState};
use vscodium_rust::state::HadesNativeState;
use vscodium_rust::ui::context_menu::{
    explorer_file_context_menu, tab_context_menu_for, ContextMenuItem, ContextMenuState,
};
use vscodium_rust::ui::inference_health::{InferenceHealthState, InferenceStatus};
use vscodium_rust::ui::input_box::{InputBoxMode, InputBoxState};
use vscodium_rust::ui::quick_open::QuickOpenState;
use vscodium_rust::ui::thought_process::AiThought;

// =========================================================================
// 1. Official Hex-Rays IDA MCP & MCP Store Integration
// =========================================================================

#[test]
fn test_ida_pro_mcp_catalog_entry() {
    let store = McpStoreState::default();
    let ida_entry = store
        .catalog
        .iter()
        .find(|e| e.id == "ida-hexrays-official")
        .expect("Official Hex-Rays IDA Pro MCP entry must be present in catalog");

    assert_eq!(ida_entry.name, "Hex-Rays IDA MCP (Official)");
    assert_eq!(ida_entry.category, McpCatalogCategory::Security);
    assert_eq!(ida_entry.command.as_deref(), Some("uvx"));
    assert!(ida_entry.args.iter().any(|a| a == "ida-mcp"));
    assert!(ida_entry.args.iter().any(|a| a == "--agent=vscodium-rust"));
    assert_eq!(ida_entry.type_.as_deref(), Some("stdio"));

    // Verify IDA installation directory env field
    let dir_env = ida_entry
        .env_fields
        .iter()
        .find(|f| f.key == "IDA_INSTALL_DIR")
        .expect("IDA_INSTALL_DIR env field must be configured");
    assert_eq!(dir_env.placeholder, "D:\\IDA Professional 9.1");
    assert!(!dir_env.secret);
}

#[test]
fn test_mobile_mcp_and_omarchy_iphone_mirror_catalog_entries() {
    let store = McpStoreState::default();

    // 1. Mobile MCP (mobile-next/mobile-mcp)
    let mobile_entry = store
        .catalog
        .iter()
        .find(|e| e.id == "mobile-mcp")
        .expect("mobile-mcp entry must be present in catalog");
    assert_eq!(mobile_entry.name, "Mobile MCP (Emulator & Real Device)");
    assert_eq!(mobile_entry.category, McpCatalogCategory::Mobile);
    assert_eq!(mobile_entry.command.as_deref(), Some("npx"));
    assert!(mobile_entry.args.iter().any(|a| a.contains("mobile-mcp")));
    assert!(mobile_entry.tags.iter().any(|t| t == "mobile-next"));
    assert!(mobile_entry.tags.iter().any(|t| t == "device-control"));

    // 2. Omarchy iPhone Mirror (daniellemky/omarchy-iphone-mirror)
    let omarchy_entry = store
        .catalog
        .iter()
        .find(|e| e.id == "omarchy-iphone-mirror")
        .expect("omarchy-iphone-mirror entry must be present in catalog");
    assert_eq!(omarchy_entry.name, "Omarchy iPhone Mirror (WiFi & USB Link)");
    assert_eq!(omarchy_entry.category, McpCatalogCategory::Mobile);
    assert_eq!(omarchy_entry.command.as_deref(), Some("npx"));
    assert!(omarchy_entry.args.iter().any(|a| a.contains("omarchy-iphone-mirror")));
    assert!(omarchy_entry.tags.iter().any(|t| t == "no-jailbreak"));
    assert!(omarchy_entry.tags.iter().any(|t| t == "daniellemky"));
}

#[test]
fn test_native_rust_mobile_bridge_and_omarchy_iphone_mirror() {
    use vscodium_rust::panels::mobile_bridge::NativeMobileBridge;

    let bridge = NativeMobileBridge::new();
    assert!(!bridge.mirror_running.load(std::sync::atomic::Ordering::SeqCst));

    // 1. Device listing tool via native Rust Mobile-MCP protocol
    let list_res = bridge.handle_mobile_mcp_tool("mobile_list_devices", &serde_json::json!({})).unwrap();
    let devices = list_res.get("devices").and_then(|d| d.as_array()).unwrap();
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0]["platform"], "ios");
    assert_eq!(devices[0]["is_physical"], true);
    assert_eq!(devices[0]["is_wifi"], true);

    // 2. Reject unknown tools cleanly with anyhow error
    let err = bridge.handle_mobile_mcp_tool("unknown_tool", &serde_json::json!({}));
    assert!(err.is_err());
}

#[test]
fn test_mcp_store_install_ida_pro_and_lifecycle() {
    let mut store = McpStoreState::default();
    assert!(!store.is_installed("ida-hexrays-official"));

    let ida_entry = store
        .catalog
        .iter()
        .find(|e| e.id == "ida-hexrays-official")
        .unwrap()
        .clone();

    let mut env = BTreeMap::new();
    env.insert("IDA_INSTALL_DIR".to_string(), "D:\\IDA Professional 9.1".to_string());

    store.install_entry(&ida_entry, env);
    assert!(store.is_installed("ida-hexrays-official"));
    assert!(store.is_installed("ida-pro"));

    let installed = store
        .installed_servers
        .iter()
        .find(|s| s.name.contains("ida"))
        .expect("installed ida server config");
    assert_eq!(installed.command, "uvx");
    assert!(installed.enabled);
    assert_eq!(
        installed.env.get("IDA_INSTALL_DIR").map(String::as_str),
        Some("D:\\IDA Professional 9.1")
    );

    // Toggle enabled status
    store.toggle_server("ida-hexrays-official");
    assert!(
        !store
            .installed_servers
            .iter()
            .find(|s| s.name.contains("ida"))
            .unwrap()
            .enabled
    );

    // Remove server
    store.remove_server("ida-hexrays-official");
    assert!(!store.is_installed("ida-hexrays-official"));
}

#[test]
fn test_mcp_store_json_formatting_and_persistence() {
    let mut store = McpStoreState::default();
    store.raw_text = r#"{"mcpServers":{"ida-pro":{"command":"uvx","args":["ida-nexus","mcp"]}}}"#.to_string();
    store.format_raw_json();
    assert!(store.raw_error.is_empty());
    assert!(store.raw_text.contains('\n'));

    let dir = std::env::temp_dir().join("hades_mcp_store_functionality_test");
    let path = dir.join("mcp_config.json");
    store.save_raw_json_to(&path);
    assert!(store.status_msg.contains("Saved"));
    assert!(store.is_installed("ida-pro"));
    let _ = fs::remove_dir_all(dir);
}

// =========================================================================
// 2. Git & SCM Engine Tests
// =========================================================================

#[test]
fn test_scm_state_default() {
    let state = ScmState::default();
    assert!(state.branch.is_empty());
    assert!(state.changes.is_empty());
    assert!(state.commits.is_empty());
    assert_eq!(state.active_subtab, ScmViewTab::Changes);
    assert!(!state.is_refreshing);
    assert!(state.status_banner.is_none());
}

#[test]
fn test_scm_parse_porcelain_status() {
    let stdout = "M  src/main.rs\n M src/lib.rs\n?? new_file.txt\nA  added.rs\nD  deleted.rs\n";
    let changes = parse_porcelain_status(stdout);
    assert_eq!(changes.len(), 5);

    // Staged modified
    assert_eq!(changes[0].path, "src/main.rs");
    assert!(changes[0].is_staged);
    assert_eq!(changes[0].status, "M");

    // Unstaged modified
    assert_eq!(changes[1].path, "src/lib.rs");
    assert!(!changes[1].is_staged);
    assert_eq!(changes[1].status, "M");

    // Untracked
    assert_eq!(changes[2].path, "new_file.txt");
    assert!(!changes[2].is_staged);
    assert_eq!(changes[2].status, "??");

    // Staged added
    assert_eq!(changes[3].path, "added.rs");
    assert!(changes[3].is_staged);
    assert_eq!(changes[3].status, "A");

    // Staged deleted
    assert_eq!(changes[4].path, "deleted.rs");
    assert!(changes[4].is_staged);
    assert_eq!(changes[4].status, "D");
}

#[test]
fn test_scm_parse_git_log_lines() {
    let stdout = "* a1b2c3d|Alice Developer|2 hours ago|feat: add native LSP bridge| (HEAD -> main, origin/main)\n* e4f5g6h|Bob Engineer|1 day ago|fix: resolve memory leak in KV cache|\n";
    let commits = parse_git_log_lines(stdout);
    assert_eq!(commits.len(), 2);

    assert_eq!(commits[0].hash, "a1b2c3d");
    assert_eq!(commits[0].author, "Alice Developer");
    assert_eq!(commits[0].time, "2 hours ago");
    assert_eq!(commits[0].message, "feat: add native LSP bridge");
    assert_eq!(
        commits[0].decoration.as_deref(),
        Some("HEAD -> main, origin/main")
    );

    assert_eq!(commits[1].hash, "e4f5g6h");
    assert_eq!(commits[1].author, "Bob Engineer");
    assert_eq!(commits[1].time, "1 day ago");
    assert_eq!(commits[1].message, "fix: resolve memory leak in KV cache");
    assert!(commits[1].decoration.is_none());
}

// =========================================================================
// 3. Search Engine & Glob Filtering Tests
// =========================================================================

#[test]
fn test_search_glob_matching() {
    assert!(matches_pattern("src/main.rs", "*.rs"));
    assert!(matches_pattern("src/lib.rs", "*.rs, *.toml"));
    assert!(!matches_pattern("src/main.js", "*.rs"));
    assert!(matches_pattern("src/main.rs", "src/*"));
    assert!(!matches_pattern("tests/test.rs", "src/*"));
    assert!(matches_pattern("any/path/file.txt", ""));
}

#[test]
fn test_search_and_replace_lifecycle() {
    let temp_dir = std::env::temp_dir().join("vscodium_engine_search_test");
    let _ = fs::create_dir_all(&temp_dir);
    let test_file = temp_dir.join("sample.rs");
    fs::write(
        &test_file,
        "fn alpha_test() {\n    let foo = 42;\n    let foo_bar = 100;\n}\n",
    )
    .unwrap();

    let mut search = SearchState::default();
    search.query = "foo".to_string();
    search.execute_search(&temp_dir);
    assert_eq!(search.matches.len(), 2);

    // Whole word search
    search.whole_word = true;
    search.execute_search(&temp_dir);
    assert_eq!(search.matches.len(), 1);
    assert_eq!(search.matches[0].line_number, 2);

    // Regex search
    search.whole_word = false;
    search.is_regex = true;
    search.query = r"let (foo) = (\d+)".to_string();
    search.execute_search(&temp_dir);
    assert_eq!(search.matches.len(), 1);

    // Replace all with regex capture group substitution
    search.replace = "let bar = $2".to_string();
    let replaced = search.replace_all(&temp_dir);
    assert_eq!(replaced, 1);

    let modified = fs::read_to_string(&test_file).unwrap();
    assert!(modified.contains("let bar = 42;"));

    let _ = fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_search_include_exclude_filters() {
    let temp_dir = std::env::temp_dir().join("vscodium_engine_filter_test");
    let _ = fs::create_dir_all(&temp_dir);
    let rs_file = temp_dir.join("hello.rs");
    let txt_file = temp_dir.join("notes.txt");
    fs::write(&rs_file, "TARGET_TOKEN in rust\n").unwrap();
    fs::write(&txt_file, "TARGET_TOKEN in txt\n").unwrap();

    let mut search = SearchState::default();
    search.query = "TARGET_TOKEN".to_string();
    search.include_pattern = "*.rs".to_string();
    search.execute_search(&temp_dir);
    assert_eq!(search.matches.len(), 1);
    assert!(search.matches[0].file_path.ends_with("hello.rs"));

    search.include_pattern.clear();
    search.exclude_pattern = "*.txt".to_string();
    search.execute_search(&temp_dir);
    assert_eq!(search.matches.len(), 1);
    assert!(search.matches[0].file_path.ends_with("hello.rs"));

    let _ = fs::remove_dir_all(&temp_dir);
}

// =========================================================================
// 4. Run Configurations & Task Execution Engine
// =========================================================================

#[test]
fn test_run_configs_jsonc_stripping() {
    let raw = r#"{
        // Single line comment
        "label": "build",
        /* Multi-line
           comment */
        "type": "shell",
    }"#;

    let stripped = strip_jsonc(raw);
    assert!(!stripped.contains("// Single line comment"));
    assert!(!stripped.contains("Multi-line"));
    assert!(stripped.contains("\"label\": \"build\""));

    let parsed: serde_json::Value = serde_json::from_str(&stripped).expect("valid json");
    assert_eq!(parsed["label"], "build");
    assert_eq!(parsed["type"], "shell");
}

#[test]
fn test_run_configs_variable_substitution() {
    let ctx = VarContext {
        workspace_folder: Some("C:/projects/myapp".to_string()),
        file: Some("C:/projects/myapp/src/main.rs".to_string()),
        line_number: Some(42),
        selected_text: Some("foo_bar".to_string()),
        exec_path: Some("C:/bin/hades.exe".to_string()),
    };

    assert_eq!(
        substitute_vars("${workspaceFolder}/target", &ctx),
        "C:/projects/myapp/target"
    );
    assert_eq!(substitute_vars("${fileBasename}", &ctx), "main.rs");
    assert_eq!(substitute_vars("${fileBasenameNoExtension}", &ctx), "main");
    assert_eq!(substitute_vars("${fileExtname}", &ctx), ".rs");
    assert_eq!(substitute_vars("${relativeFile}", &ctx), "src/main.rs");
    assert_eq!(substitute_vars("${lineNumber}", &ctx), "42");
    assert_eq!(substitute_vars("${selectedText}", &ctx), "foo_bar");
}

#[test]
fn test_run_configs_build_task_command_with_escaping() {
    let task = VsCodeTask {
        label: "test".to_string(),
        task_type: Some("shell".to_string()),
        command: Some("cargo".to_string()),
        args: vec![
            "test".to_string(),
            "--test".to_string(),
            "my test suite".to_string(),
        ],
        cwd: None,
        group: None,
        is_default: false,
    };

    let ctx = VarContext::default();
    let cmd = build_task_command(&task, &ctx);
    assert_eq!(cmd, "cargo test --test \"my test suite\"");
}

#[test]
fn test_run_configs_parse_launch_and_tasks() {
    let tasks_raw = r#"{
        "version": "2.0.0",
        "tasks": [
            {
                "label": "cargo build",
                "type": "shell",
                "command": "cargo",
                "args": ["build", "--release"],
                "isDefault": true,
            }
        ]
    }"#;

    let tasks = parse_tasks_json(tasks_raw);
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].label, "cargo build");
    assert_eq!(tasks[0].args, vec!["build", "--release"]);
    assert!(tasks[0].is_default);

    let launch_raw = r#"{
        "version": "0.2.0",
        "configurations": [
            {
                "name": "Debug App",
                "type": "lldb",
                "request": "launch",
                "program": "${workspaceFolder}/target/debug/app",
                "preLaunchTask": "cargo build"
            }
        ]
    }"#;

    let configs = parse_launch_json(launch_raw);
    assert_eq!(configs.len(), 1);
    assert_eq!(configs[0].name, "Debug App");
    assert_eq!(configs[0].pre_launch_task.as_deref(), Some("cargo build"));
}

// =========================================================================
// 5. Ports & Network Listener Engine
// =========================================================================

#[test]
fn test_ports_parse_netstat() {
    let sample = r#"
Active Connections

  Proto  Local Address          Foreign Address        State           PID
  TCP    0.0.0.0:135            0.0.0.0:0              LISTENING       1044
  TCP    0.0.0.0:3000           0.0.0.0:0              LISTENING       24012
  TCP    127.0.0.1:5173         0.0.0.0:0              LISTENING       18900
  TCP    127.0.0.1:5173         127.0.0.1:59021        ESTABLISHED     18900
  TCP    [::]:8080              [::]:0                 LISTENING       8430
"#;

    let ports = parse_netstat_output(sample);
    assert_eq!(ports.len(), 4);
    assert_eq!(ports[0].port, 135);
    assert_eq!(ports[1].port, 3000);
    assert_eq!(ports[2].port, 5173);
    assert_eq!(ports[3].port, 8080);
}

#[test]
fn test_ports_forwarding_lifecycle() {
    let mut state = PortsState::default();
    state.forwarded_ports.clear();

    state.forward_port(3000, Some("My App".to_string()));
    assert_eq!(state.forwarded_ports.len(), 1);
    assert_eq!(state.forwarded_ports[0].local_port, 3000);
    assert_eq!(state.forwarded_ports[0].label, "My App");

    // Duplicate forward should be a no-op
    state.forward_port(3000, Some("Duplicate".to_string()));
    assert_eq!(state.forwarded_ports.len(), 1);

    // Add second port
    state.forward_port(8080, None);
    assert_eq!(state.forwarded_ports.len(), 2);
    assert_eq!(state.forwarded_ports[1].label, "localhost:8080");

    // Unforward
    state.unforward_port(3000);
    assert_eq!(state.forwarded_ports.len(), 1);
    assert_eq!(state.forwarded_ports[0].local_port, 8080);
}

// =========================================================================
// 6. Markdown Preview Engine
// =========================================================================

#[test]
fn test_markdown_parser_headings_and_toc() {
    let md = "# Title\n\n## Subtitle\n\n### Section 1";
    let (blocks, toc) = parse_markdown(md);

    assert_eq!(blocks.len(), 3);
    assert_eq!(
        blocks[0],
        MarkdownBlock::Heading {
            level: 1,
            text: "Title".to_string()
        }
    );
    assert_eq!(
        blocks[1],
        MarkdownBlock::Heading {
            level: 2,
            text: "Subtitle".to_string()
        }
    );
    assert_eq!(
        blocks[2],
        MarkdownBlock::Heading {
            level: 3,
            text: "Section 1".to_string()
        }
    );

    assert_eq!(toc.len(), 3);
    assert_eq!(toc[0].level, 1);
    assert_eq!(toc[0].text, "Title");
    assert_eq!(toc[1].level, 2);
    assert_eq!(toc[1].text, "Subtitle");
}

#[test]
fn test_markdown_parser_code_block() {
    let md = "```rust\nfn main() {\n    println!(\"Hello\");\n}\n```";
    let (blocks, _) = parse_markdown(md);

    assert_eq!(blocks.len(), 1);
    match &blocks[0] {
        MarkdownBlock::CodeBlock { lang, code } => {
            assert_eq!(lang, "rust");
            assert!(code.contains("println!"));
        }
        _ => panic!("Expected CodeBlock"),
    }
}

#[test]
fn test_markdown_parser_lists_and_tasks() {
    let md = "- [ ] Unfinished task\n- [x] Completed task\n* Normal bullet\n1. First step";
    let (blocks, _) = parse_markdown(md);

    assert_eq!(blocks.len(), 4);
    assert_eq!(
        blocks[0],
        MarkdownBlock::ListItem {
            ordered: false,
            number: 0,
            text: "Unfinished task".to_string(),
            is_task: true,
            checked: false,
        }
    );
    assert_eq!(
        blocks[1],
        MarkdownBlock::ListItem {
            ordered: false,
            number: 0,
            text: "Completed task".to_string(),
            is_task: true,
            checked: true,
        }
    );
}

// =========================================================================
// 7. Android Logcat ThreadTime Parser
// =========================================================================

#[test]
fn test_logcat_parse_threadtime_and_filtering() {
    let raw = "03-15 10:12:01.234  1234  5678 E MyTag: Something failed";
    let entry = parse_logcat_line(raw);
    assert_eq!(entry.level.as_deref(), Some("E"));
    assert_eq!(entry.tag.as_deref(), Some("MyTag"));
    assert!(entry.message.contains("Something failed"));

    // Short line fallback
    let raw_short = "garbled line without structure";
    let entry_short = parse_logcat_line(raw_short);
    assert_eq!(entry_short.raw, raw_short);
    assert!(entry_short.level.is_none());

    // Filter matching
    let err = parse_logcat_line("03-15 10:12:01.234  1  2 E MyTag: boom");
    let info = parse_logcat_line("03-15 10:12:01.234  1  2 I MyTag: hello world");
    assert!(filter_matches("E", &err));
    assert!(!filter_matches("E", &info));
    assert!(filter_matches("hello", &info));
    assert!(!filter_matches("hello", &err));
    assert!(filter_matches("", &info));
}

// =========================================================================
// 8. Git Graph History Engine
// =========================================================================

#[test]
fn test_git_graph_log_and_lanes() {
    let sample = "e2b01234567890abcdef|Alice Developer|2 hours ago|feat: implement git graph parser|d1a09876543210 fedcba0987654321\n\
                  d1a09876543210fedcba|Bob Architect|5 hours ago|refactor: layout store|c09876543210fedc\n\
                  fedcba09876543210123|Charlie Tester|1 day ago|test: add unit tests|c09876543210fedc\n\
                  c09876543210fedcba98|Alice Developer|2 days ago|initial commit|";

    let mut commits = GitGraphState::parse_git_log(sample);
    assert_eq!(commits.len(), 4);

    assert_eq!(commits[0].short_hash, "e2b0123");
    assert_eq!(commits[0].author, "Alice Developer");
    assert_eq!(commits[0].author_initials, "AD");
    assert_eq!(commits[0].parents.len(), 2);
    assert_eq!(commits[0].parents[0], "d1a09876543210");
    assert_eq!(commits[0].parents[1], "fedcba0987654321");

    GitGraphState::assign_lanes(&mut commits);
    assert_eq!(commits[0].lane, 0);
}

#[test]
fn test_git_graph_diff_lines() {
    let diff_sample = "diff --git a/src/main.rs b/src/main.rs\n\
                       index 1234567..abcdef0 100644\n\
                       --- a/src/main.rs\n\
                       +++ b/src/main.rs\n\
                       @@ -10,4 +10,5 @@\n\
                        fn main() {\n\
                       -    println!(\"old\");\n\
                       +    println!(\"new\");\n\
                       +    println!(\"second\");\n\
                        }";

    let lines = GitGraphState::parse_diff(diff_sample);
    assert_eq!(lines.len(), 10);
    assert_eq!(lines[0].1, "header");
    assert_eq!(lines[4].1, "hunk");
    assert_eq!(lines[5].1, "plain");
    assert_eq!(lines[6].1, "del");
    assert_eq!(lines[7].1, "add");
    assert_eq!(lines[8].1, "add");
    assert_eq!(lines[9].1, "plain");
}

// =========================================================================
// 9. Debug Console Engine
// =========================================================================

#[test]
fn test_debug_console_eval_and_commands() {
    let mut state = DebugConsoleState::default();
    state.clear();
    assert!(state.entries.is_empty());

    let status = DebugSessionStatus::Running;
    state.evaluate("10 + 25", &status);

    assert_eq!(state.entries.len(), 2);
    assert_eq!(state.entries[0].kind, ConsoleEntryKind::Input);
    assert_eq!(state.entries[0].content, "10 + 25");
    assert_eq!(state.entries[1].kind, ConsoleEntryKind::Output);
    assert_eq!(state.entries[1].content, "35");

    assert!(state.history.contains(&"10 + 25".to_string()));

    // Builtin command check
    state.evaluate("help", &status);
    assert!(state
        .entries
        .last()
        .unwrap()
        .content
        .contains("Available commands"));
}

// =========================================================================
// 10. Background Jobs Engine
// =========================================================================

#[test]
fn test_jobs_lifecycle_and_cancellation() {
    let mut state = JobsState::default();
    state.jobs.clear();
    assert_eq!(state.running_count(), 0);

    let id = state.register("Build Crates", "Compiling hades", true);
    assert_eq!(state.running_count(), 1);

    state.update(&id, 50, JobStatus::Running);
    let job = state.jobs.iter().find(|j| j.id == id).unwrap();
    assert_eq!(job.progress, 50);
    assert_eq!(job.status, JobStatus::Running);

    state.complete(&id, true);
    let job = state.jobs.iter().find(|j| j.id == id).unwrap();
    assert_eq!(job.progress, 100);
    assert_eq!(job.status, JobStatus::Completed);
    assert_eq!(state.running_count(), 0);

    state.clear_completed();
    assert!(state.jobs.is_empty());

    // Test cancellation
    let id_cancel = state.register("Long Task", "Running...", true);
    assert_eq!(state.running_count(), 1);
    state.cancel(&id_cancel);
    let job = state.jobs.iter().find(|j| j.id == id_cancel).unwrap();
    assert_eq!(job.status, JobStatus::Cancelled);
    assert_eq!(state.running_count(), 0);
}

// =========================================================================
// 11. Keybindings & Command Registry
// =========================================================================

#[test]
fn test_keybindings_catalog_and_filtering() {
    let state = KeybindingsState::new();
    let registry = CommandRegistry::new();
    assert_eq!(
        state.items.len(),
        registry.all().len(),
        "keybinding catalog must contain exactly one row per registered command"
    );

    let categories = state.categories();
    assert_eq!(categories.first().map(String::as_str), Some("All"));

    // Unbound command indicator
    assert!(state.items.iter().any(|i| i.key == "Not bound"));
}

// =========================================================================
// 12. Outline Symbol Navigation
// =========================================================================

#[test]
fn test_outline_state_defaults_and_toggle() {
    let mut state = OutlineState::default();
    assert!(state.follow_cursor);
    assert!(state.filter_query.is_empty());
    assert!(!state.is_expanded("foo"));

    state.toggle_expanded("foo");
    assert!(state.is_expanded("foo"));

    state.toggle_expanded("foo");
    assert!(!state.is_expanded("foo"));

    state.toggle_follow_cursor();
    assert!(!state.follow_cursor);
}

// =========================================================================
// 13. Quick Open Modes & Prefixes
// =========================================================================

#[test]
fn test_quick_open_modes_and_queries() {
    let mut qo = QuickOpenState::default();
    assert!(!qo.is_open);
    assert!(!qo.is_command_mode());
    assert!(!qo.is_symbol_mode());
    assert!(!qo.is_workspace_symbol_mode());
    assert!(!qo.is_line_mode());

    // Command mode >
    qo.query = "> Git: Commit".to_string();
    assert!(qo.is_command_mode());
    assert!(!qo.is_symbol_mode());

    // Symbol mode @
    qo.query = "@update_state".to_string();
    assert!(!qo.is_command_mode());
    assert!(qo.is_symbol_mode());

    // Workspace symbol mode #
    qo.query = "#HadesNativeState".to_string();
    assert!(!qo.is_symbol_mode());
    assert!(qo.is_workspace_symbol_mode());

    // Line jump mode :
    qo.query = ":142".to_string();
    assert!(!qo.is_workspace_symbol_mode());
    assert!(qo.is_line_mode());
}

// =========================================================================
// 14. InputBox Lifecycle & Filename Validation
// =========================================================================

#[test]
fn test_input_box_lifecycle_and_validation() {
    let mut ib = InputBoxState::default();
    assert!(!ib.is_open);

    // New file mode
    ib.open_new_file(Some(PathBuf::from("/workspace/src")));
    assert!(ib.is_open);
    assert_eq!(ib.mode, InputBoxMode::NewFile);
    assert_eq!(ib.title, "New File");
    assert_eq!(ib.target_dir, Some(PathBuf::from("/workspace/src")));

    // Invalid character validation (< > : " | ? *)
    ib.value = "my<file>.rs".to_string();
    ib.validate();
    assert!(ib.error.is_some());
    assert!(ib.error.as_ref().unwrap().contains("Filename cannot contain '<'"));

    ib.value = "valid_module.rs".to_string();
    ib.validate();
    assert!(ib.error.is_none());

    // Rename mode
    let target = PathBuf::from("/workspace/src/old_name.rs");
    ib.open_rename(target.clone());
    assert_eq!(ib.mode, InputBoxMode::Rename);
    assert_eq!(ib.value, "old_name.rs");
    assert_eq!(ib.target_path, Some(target));

    // Close resets state
    ib.close();
    assert!(!ib.is_open);
    assert!(ib.value.is_empty());
    assert!(ib.target_path.is_none());
}

// =========================================================================
// 15. Inference Health State & Model Selection
// =========================================================================

#[test]
fn test_inference_health_probe_and_selection() {
    let mut health = InferenceHealthState::default();
    assert_eq!(health.status, InferenceStatus::Checking);
    assert_eq!(health.status.label(), "Checking...");
    assert_eq!(InferenceStatus::Connected.label(), "Connected");
    assert_eq!(InferenceStatus::Disconnected.label(), "Disconnected");

    // Toggle visibility
    assert!(!health.visible);
    health.toggle_visibility();
    assert!(health.visible);

    // Model selection with dynamic provider resolution
    health.select_model("Claude 3.5 Sonnet");
    let active = health.models.iter().find(|m| m.is_active).unwrap();
    assert_eq!(active.id, "Claude 3.5 Sonnet");
    assert_eq!(active.provider, "cloud-byok");

    // Ternary Bonsai local routing to Kortex
    health.select_model("bonsai-8b-instruct");
    let active_bonsai = health.models.iter().find(|m| m.is_active).unwrap();
    assert_eq!(active_bonsai.provider, "kortex");
    assert_eq!(active_bonsai.quant, "Q2_0 (1.58-bit)");
}

// =========================================================================
// 16. Context Menu Actions & Presets
// =========================================================================

#[test]
fn test_context_menu_items_and_presets() {
    let mut menu = ContextMenuState::default();
    assert!(!menu.is_open);

    let explorer_items = explorer_file_context_menu();
    assert!(explorer_items.len() >= 8);

    // Verify presence of Open, Rename, Delete
    let has_rename = explorer_items.iter().any(|item| match item {
        ContextMenuItem::Action { label, .. } => label.starts_with("Rename"),
        _ => false,
    });
    let has_delete = explorer_items.iter().any(|item| match item {
        ContextMenuItem::Action { label, danger, .. } => label == "Delete" && *danger,
        _ => false,
    });
    assert!(has_rename);
    assert!(has_delete);

    // Tab context menu
    let tab_items = tab_context_menu_for(false);
    assert!(tab_items.iter().any(|item| match item {
        ContextMenuItem::Action { label, .. } => label == "Pin Tab",
        _ => false,
    }));
    let tab_pinned = tab_context_menu_for(true);
    assert!(tab_pinned.iter().any(|item| match item {
        ContextMenuItem::Action { label, .. } => label == "Unpin Tab",
        _ => false,
    }));

    // Open & close lifecycle
    menu.open(100.0, 200.0, explorer_items, "/workspace/main.rs".to_string());
    assert!(menu.is_open);
    assert_eq!(menu.position_x, 100.0);
    assert_eq!(menu.position_y, 200.0);
    assert_eq!(menu.context, "/workspace/main.rs");

    menu.close();
    assert!(!menu.is_open);
    assert!(menu.items.is_empty());
}

// =========================================================================
// 17. AI Thought Parsing (JSON & Arrow Structured Syntax)
// =========================================================================

#[test]
fn test_parse_thought_variants() {
    // 1. JSON formatted reasoning block
    let json_raw = r#"{"logic": "Analyze symbol references across AST", "action": "CrossReference", "confidence": 0.98, "step": "Phase 1"}"#;
    let thought_json = AiThought::parse(json_raw);
    assert_eq!(thought_json.logic, "Analyze symbol references across AST");
    assert_eq!(thought_json.action, "CrossReference");
    assert_eq!(thought_json.confidence, Some(0.98));
    assert_eq!(thought_json.step.as_deref(), Some("Phase 1"));

    // 2. Arrow structured syntax: "Action -> Logic"
    let arrow_raw = "Inspect LSP Diagnostics -> Check if there are compile errors in modified crates";
    let thought_arrow = AiThought::parse(arrow_raw);
    assert_eq!(thought_arrow.action, "Inspect LSP Diagnostics");
    assert_eq!(thought_arrow.logic, "Check if there are compile errors in modified crates");

    // 3. Plain reasoning text
    let plain_raw = "Optimizing memory layout of AST nodes.";
    let thought_plain = AiThought::parse(plain_raw);
    assert_eq!(thought_plain.action, "Autonomous Reasoning");
    assert_eq!(thought_plain.logic, "Optimizing memory layout of AST nodes.");
}

// =========================================================================
// 18. Network Routing & Block Outbound Enforcement
// =========================================================================

#[test]
fn test_block_outbound_network_routing() {
    let mut state = HadesNativeState::new();

    // Default BYOK cloud provider selection
    state.set_cloud_agent_model("claude-3-5-sonnet", "anthropic");
    let (p, url) = state.resolve_ai_provider_and_url("claude-3-5-sonnet");
    assert_eq!(p, "anthropic");
    assert!(url.is_none());

    // When outbound network is blocked, bypass cloud and force localhost backend
    state.settings.block_outbound_network = true;
    state.inference.backend = "lemonade".to_string();
    state.inference.server_running = false;
    let (p_blocked, url_blocked) = state.resolve_ai_provider_and_url("claude-3-5-sonnet");
    assert_eq!(p_blocked, "lemonade");
    assert_eq!(url_blocked.as_deref(), Some("http://127.0.0.1:13305"));

    // When Kortex server is active, route to localhost 8001
    state.inference.backend = "kortex".to_string();
    state.inference.server_running = true;
    let (p_kortex, url_kortex) = state.resolve_ai_provider_and_url("claude-3-5-sonnet");
    assert_eq!(p_kortex, "kortex");
    assert_eq!(url_kortex.as_deref(), Some("http://127.0.0.1:8001"));
}

// =========================================================================
// 19. VSX Extension Manager Initialization
// =========================================================================

#[test]
fn test_vsx_manager_lifecycle() {
    let temp_dir = std::env::temp_dir().join(format!(
        "vsx_mgr_test_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));

    let mgr = VsxManager::new(temp_dir.clone());
    assert_eq!(mgr.extensions_dir, temp_dir);
    assert!(!mgr.is_searching);
    assert!(mgr.marketplace_results.is_empty());

    let _ = fs::remove_dir_all(&temp_dir);
}

// =========================================================================
// 20. LSP URI & Edit Parsing
// =========================================================================

#[test]
fn test_lsp_uri_and_edit_parsing() {
    // 1. URI normalization
    let path = Path::new("C:/Users/test/workspace/main.rs");
    let uri = path_to_uri(path);
    assert!(uri.starts_with("file:///"));
    assert!(uri.contains("C:/Users/test/workspace/main.rs"));

    let roundtrip_path = uri_to_path(&uri);
    assert!(roundtrip_path.to_string_lossy().contains("workspace"));

    // 2. Text edits parsing
    let edits_json = serde_json::json!([
        {
            "range": {
                "start": { "line": 10, "character": 4 },
                "end": { "line": 10, "character": 12 }
            },
            "newText": "replacement_identifier"
        }
    ]);
    let parsed_edits = parse_text_edits(&edits_json);
    assert_eq!(parsed_edits.len(), 1);
    assert_eq!(parsed_edits[0].range.start.line, 10);
    assert_eq!(parsed_edits[0].range.start.character, 4);
    assert_eq!(parsed_edits[0].new_text, "replacement_identifier");

    // 3. WorkspaceEdit parsing
    let ws_json = serde_json::json!({
        "changes": {
            "file:///C:/Users/test/workspace/main.rs": [
                {
                    "range": {
                        "start": { "line": 0, "character": 0 },
                        "end": { "line": 0, "character": 5 }
                    },
                    "newText": "pub fn"
                }
            ]
        }
    });
    let ws_edit = parse_workspace_edit(&ws_json);
    assert_eq!(ws_edit.changes.len(), 1);

    // 4. Document symbols parsing
    let sym_json = serde_json::json!([
        {
            "name": "HadesNativeState",
            "kind": 23, // Struct
            "range": {
                "start": { "line": 50, "character": 0 },
                "end": { "line": 100, "character": 1 }
            },
            "children": [
                {
                    "name": "new",
                    "kind": 6, // Method
                    "range": {
                        "start": { "line": 52, "character": 4 },
                        "end": { "line": 55, "character": 5 }
                    }
                }
            ]
        }
    ]);
    let syms = parse_document_symbols(&sym_json);
    assert_eq!(syms.len(), 1);
    assert_eq!(syms[0].name, "HadesNativeState");
    assert_eq!(syms[0].kind, SymbolKind::Struct);
    assert_eq!(syms[0].children.len(), 1);
    assert_eq!(syms[0].children[0].name, "new");
    assert_eq!(syms[0].children[0].kind, SymbolKind::Method);
}


#[test]
fn standard_task_options_and_default_group_survive_parsing() {
    let tasks = parse_tasks_json(r#"{
        "tasks": [
            {"label":"broken", "command":3},
            {"label":"Build", "type":"process", "command":"cargo", "args":["check"],
             "options":{"cwd":"${workspaceFolder}/backend"},
             "group":{"kind":"build","isDefault":true}}
        ]
    }"#);
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].cwd.as_deref(), Some("${workspaceFolder}/backend"));
    assert_eq!(tasks[0].group.as_deref(), Some("build"));
    assert!(tasks[0].is_default);
}
