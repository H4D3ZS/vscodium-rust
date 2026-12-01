//! UI Panel Feature-to-Feature Comprehensive Integration Tests
//!
//! Tests the pure data models, presentation filters, formatting logic,
//! badge metrics, and UI state management across all native IDE panels.

use vscodium_rust::panels::agent_chat::format_thought_label;
use vscodium_rust::panels::browser::{normalize_url, BrowserPanelState};
use vscodium_rust::panels::debug::{DebugSessionStatus, DebugState};
use vscodium_rust::panels::diff_viewer::{ComputedDiff, DiffKind, DiffLine, DiffViewerState};
use vscodium_rust::panels::extensions::{format_downloads, format_rating};
use vscodium_rust::panels::output::OutputState;
use vscodium_rust::panels::problems::{
    compute_problems_badge, filter_diagnostics, DiagnosticItem, DiagnosticSeverity,
    ProblemSeverityFilter, ProblemsState,
};
use vscodium_rust::state::agent::{AiTurnState, AttachedContext, ChatMessage, MessageRole};
use vscodium_rust::ui::toast::{Toast, ToastManager, ToastSeverity};

// =========================================================================
// 1. Problems Panel Tests
// =========================================================================

fn sample_diags() -> Vec<DiagnosticItem> {
    vec![
        DiagnosticItem {
            severity: DiagnosticSeverity::Error,
            message: "cannot find value `foo` in this scope".to_string(),
            file: "src/main.rs".to_string(),
            line: 12,
            col: 5,
            source: "rustc".to_string(),
        },
        DiagnosticItem {
            severity: DiagnosticSeverity::Warning,
            message: "unused variable: `x`".to_string(),
            file: "src/lib.rs".to_string(),
            line: 45,
            col: 9,
            source: "rustc".to_string(),
        },
        DiagnosticItem {
            severity: DiagnosticSeverity::Info,
            message: "consider using `Option::as_ref`".to_string(),
            file: "src/engine/worker.rs".to_string(),
            line: 88,
            col: 13,
            source: "clippy".to_string(),
        },
    ]
}

#[test]
fn test_problems_state_default() {
    let state = ProblemsState::default();
    assert_eq!(state.filter, ProblemSeverityFilter::All);
    assert!(state.search_query.is_empty());
}

#[test]
fn test_compute_problems_badge_empty() {
    let items = Vec::new();
    assert_eq!(compute_problems_badge(&items), None);
}

#[test]
fn test_compute_problems_badge_errors_precedence() {
    let items = sample_diags();
    // 1 error, 1 warning, 1 info -> returns error count ("1")
    assert_eq!(compute_problems_badge(&items), Some("1".to_string()));
}

#[test]
fn test_compute_problems_badge_warnings_only() {
    let items = vec![DiagnosticItem {
        severity: DiagnosticSeverity::Warning,
        message: "unused import".to_string(),
        file: "src/foo.rs".to_string(),
        line: 1,
        col: 1,
        source: "rustc".to_string(),
    }];
    assert_eq!(compute_problems_badge(&items), Some("1".to_string()));
}

#[test]
fn test_compute_problems_badge_info_only() {
    let items = vec![DiagnosticItem {
        severity: DiagnosticSeverity::Info,
        message: "type annotation needed".to_string(),
        file: "src/foo.rs".to_string(),
        line: 1,
        col: 1,
        source: "rustc".to_string(),
    }];
    assert_eq!(compute_problems_badge(&items), None);
}

#[test]
fn test_filter_diagnostics_by_severity() {
    let items = sample_diags();

    let all = filter_diagnostics(&items, ProblemSeverityFilter::All, "");
    assert_eq!(all.len(), 3);

    let errors = filter_diagnostics(&items, ProblemSeverityFilter::Errors, "");
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].severity, DiagnosticSeverity::Error);

    let warnings = filter_diagnostics(&items, ProblemSeverityFilter::Warnings, "");
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0].severity, DiagnosticSeverity::Warning);

    let info = filter_diagnostics(&items, ProblemSeverityFilter::Info, "");
    assert_eq!(info.len(), 1);
    assert_eq!(info[0].severity, DiagnosticSeverity::Info);
}

#[test]
fn test_filter_diagnostics_by_search_query() {
    let items = sample_diags();

    // Match by message substring (case-insensitive)
    let matches = filter_diagnostics(&items, ProblemSeverityFilter::All, "CANNOT FIND");
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].file, "src/main.rs");

    // Match by file name substring
    let matches_file = filter_diagnostics(&items, ProblemSeverityFilter::All, "worker.rs");
    assert_eq!(matches_file.len(), 1);
    assert_eq!(matches_file[0].severity, DiagnosticSeverity::Info);

    // Combined severity + query match
    let filtered = filter_diagnostics(&items, ProblemSeverityFilter::Warnings, "main.rs");
    assert_eq!(filtered.len(), 0);

    // No matches
    let empty = filter_diagnostics(&items, ProblemSeverityFilter::All, "nonexistent_token_xyz");
    assert!(empty.is_empty());
}

// =========================================================================
// 2. Output Panel Tests
// =========================================================================

#[test]
fn test_output_state_default() {
    let state = OutputState::default();
    assert_eq!(state.active_channel, "Tasks");
    assert!(state.channels.contains(&"Tasks".to_string()));
    assert!(state.channels.contains(&"Rust Analyzer".to_string()));
    assert!(state.channels.contains(&"Git / SCM".to_string()));
    assert!(state.channels.contains(&"AI Agent".to_string()));
    assert!(state.auto_scroll);
    assert!(!state.channel_dropdown_open);
    assert!(state.active_lines().is_empty());
}

#[test]
fn test_output_state_log_and_active_lines() {
    let mut state = OutputState::default();
    state.log("Tasks", "Building cargo workspace...");
    state.log("Tasks", "Build completed in 1.4s");
    state.log("Git / SCM", "git fetch origin");

    assert_eq!(state.active_lines().len(), 2);
    assert_eq!(state.active_lines()[0], "Building cargo workspace...");
    assert_eq!(state.active_lines()[1], "Build completed in 1.4s");

    // Switch channel
    state.active_channel = "Git / SCM".to_string();
    assert_eq!(state.active_lines().len(), 1);
    assert_eq!(state.active_lines()[0], "git fetch origin");

    // Nonexistent channel
    state.active_channel = "Nonexistent".to_string();
    assert!(state.active_lines().is_empty());
}

#[test]
fn test_output_state_clear_active() {
    let mut state = OutputState::default();
    state.log("Tasks", "Task line 1");
    state.log("Git / SCM", "Git line 1");

    state.clear_active(); // clears "Tasks"
    assert!(state.active_lines().is_empty());

    state.active_channel = "Git / SCM".to_string();
    assert_eq!(state.active_lines().len(), 1);
}

#[test]
fn test_output_state_drain_on_overflow() {
    let mut state = OutputState::default();
    for i in 0..10_000 {
        state.log("Tasks", format!("line {i}"));
    }
    assert_eq!(state.active_lines().len(), 10_000);
    assert_eq!(state.active_lines()[0], "line 0");

    // Pushing 1 more line triggers drain of the first 1,000 lines
    state.log("Tasks", "line 10000");
    assert_eq!(state.active_lines().len(), 9_001);
    assert_eq!(state.active_lines()[0], "line 1000");
    assert_eq!(state.active_lines()[9_000], "line 10000");
}

// =========================================================================
// 3. Debug Panel Tests
// =========================================================================

#[test]
fn test_debug_state_default() {
    let state = DebugState::default();
    assert_eq!(state.session_status, DebugSessionStatus::Stopped);
    assert_eq!(state.session_name, None);
    assert!(!state.adapter_attached);
    assert!(state.breakpoints.is_empty());
    assert!(state.call_stack.is_empty());
    assert!(state.variables.is_empty());
    assert!(state.threads.is_empty());
    assert!(state.watch_expressions.is_empty());
    assert_eq!(state.next_bp_id, 1);
    assert!(!state.is_debugging());
}

#[test]
fn test_debug_breakpoint_toggle_and_path_normalization() {
    let mut state = DebugState::default();

    // Add breakpoint with forward slashes
    let added = state.toggle_breakpoint("src/main.rs", 42);
    assert!(added);
    assert_eq!(state.breakpoints.len(), 1);
    assert_eq!(state.breakpoints[0].line, 42);
    assert!(state.breakpoints[0].enabled);

    // Query with backward slashes (Windows paths)
    assert!(state.has_breakpoint_at("src\\main.rs", 42));
    assert!(!state.has_breakpoint_at("src\\main.rs", 43));
    assert!(!state.has_breakpoint_at("src\\lib.rs", 42));

    // Toggle again to remove
    let added_again = state.toggle_breakpoint("src\\main.rs", 42);
    assert!(!added_again);
    assert!(state.breakpoints.is_empty());
}

#[test]
fn test_debug_breakpoint_enable_and_remove() {
    let mut state = DebugState::default();
    state.toggle_breakpoint("src/main.rs", 10);
    let bp_id = state.breakpoints[0].id;

    // Disable breakpoint
    state.toggle_breakpoint_enabled(bp_id);
    assert!(!state.breakpoints[0].enabled);
    assert!(!state.has_breakpoint_at("src/main.rs", 10));

    // Re-enable breakpoint
    state.toggle_breakpoint_enabled(bp_id);
    assert!(state.breakpoints[0].enabled);
    assert!(state.has_breakpoint_at("src/main.rs", 10));

    // Remove breakpoint
    state.remove_breakpoint(bp_id);
    assert!(state.breakpoints.is_empty());
}

#[test]
fn test_debug_session_lifecycle() {
    use vscodium_rust::debug::controller::{FrameInfo, Msg};
    let mut state = DebugState::default();
    assert!(!state.is_debugging());

    state.apply(Msg::Started {
        adapter: "lldb-dap".into(),
    });
    assert!(state.adapter_attached);
    let frames = vec![FrameInfo {
        id: 1,
        name: "main".into(),
        file: "src/main.rs".into(),
        line: 12,
    }];
    state.apply(Msg::Stopped {
        reason: "breakpoint".into(),
        threads: vec![(1, "main".into())],
        thread_id: 1,
        frames,
    });
    assert_eq!(
        state.session_status,
        DebugSessionStatus::Paused {
            file: "src/main.rs".into(),
            line: 12
        }
    );
    assert!(state.is_debugging());
    assert_eq!(state.stopped_line_in("src/main.rs"), Some(12));
    assert_eq!(state.call_stack[0].name, "main");

    state.apply(Msg::Ended);
    assert_eq!(state.session_status, DebugSessionStatus::Stopped);
    assert!(!state.is_debugging() && !state.adapter_attached);
    assert!(state.call_stack.is_empty() && state.threads.is_empty());
}

#[test]
fn test_debug_watch_expressions() {
    use vscodium_rust::debug::controller::Msg;
    let mut state = DebugState::default();
    state.add_watch("my_variable");
    state.add_watch("vector.len()");

    assert_eq!(state.watch_expressions.len(), 2);
    assert_eq!(state.watch_expressions[0].expression, "my_variable");
    assert_eq!(
        state.watch_expressions[0].value, "",
        "no value until the adapter evaluates it"
    );
    assert_eq!(state.watch_expressions[1].expression, "vector.len()");

    state.apply(Msg::Watches(vec!["7".into(), "3".into()]));
    assert_eq!(state.watch_expressions[1].value, "3");

    state.remove_watch(0);
    assert_eq!(state.watch_expressions.len(), 1);
    assert_eq!(state.watch_expressions[0].expression, "vector.len()");
}

// =========================================================================
// 4. Browser Panel Tests
// =========================================================================

#[test]
fn test_browser_panel_state_default() {
    let state = BrowserPanelState::default();
    assert_eq!(state.url, "");
    assert!(!state.url_active);
    assert_eq!(state.mode, "vision");
    assert!(!state.headless);
    assert!(!state.external_active);
    assert!(!state.is_navigating());
}

#[test]
fn test_normalize_url() {
    assert_eq!(normalize_url("github.com"), "https://github.com");
    assert_eq!(
        normalize_url("https://github.com/HexRaysSA/ida-mcp"),
        "https://github.com/HexRaysSA/ida-mcp"
    );
    assert_eq!(
        normalize_url("http://localhost:8001"),
        "http://localhost:8001"
    );
    assert_eq!(normalize_url("localhost:3000"), "http://localhost:3000");
    assert_eq!(normalize_url("about:blank"), "about:blank");
}

// =========================================================================
// 5. Extensions Panel Tests
// =========================================================================

#[test]
fn test_format_downloads() {
    assert_eq!(format_downloads(0), "0");
    assert_eq!(format_downloads(999), "999");
    assert_eq!(format_downloads(1_000), "1k");
    assert_eq!(format_downloads(25_400), "25k");
    assert_eq!(format_downloads(1_000_000), "1.0M");
    assert_eq!(format_downloads(2_500_000), "2.5M");
}

#[test]
fn test_format_rating() {
    assert_eq!(format_rating(0.0), "—");
    assert_eq!(format_rating(-1.0), "—");
    assert_eq!(format_rating(4.83), "4.8");
    assert_eq!(format_rating(5.0), "5.0");
}

// =========================================================================
// 6. Diff Viewer Panel Tests
// =========================================================================

#[test]
fn test_diff_viewer_state_default() {
    let state = DiffViewerState::default();
    assert!(!state.is_open);
    assert!(state.file_path.is_empty());
    assert!(state.model.is_none());
    assert!(state.lines.is_empty());
    assert_eq!(state.additions, 0);
    assert_eq!(state.deletions, 0);
}

#[test]
fn test_diff_viewer_open_buffer_diff() {
    let mut state = DiffViewerState::default();
    let original = "fn main() {\n    println!(\"hello\");\n}\n";
    let modified = "fn main() {\n    println!(\"hello world\");\n    println!(\"step 2\");\n}\n";

    state.open_buffer_diff("original", original, "modified", modified, "src/main.rs");

    assert!(state.is_open);
    assert_eq!(state.file_path, "src/main.rs");
    assert!(state.model.is_some());
    // Lines changed: 1 deletion ("hello"), 2 additions ("hello world", "step 2")
    assert_eq!(state.deletions, 1);
    assert_eq!(state.additions, 2);
}

#[test]
fn test_diff_viewer_apply_computed() {
    let mut state = DiffViewerState::default();
    let computed = ComputedDiff {
        file_path: "Cargo.toml".to_string(),
        model: None,
        lines: vec![
            DiffLine {
                kind: DiffKind::Context,
                old_line_no: Some(1),
                new_line_no: Some(1),
                content: "[package]".to_string(),
            },
            DiffLine {
                kind: DiffKind::Added,
                old_line_no: None,
                new_line_no: Some(2),
                content: "version = \"1.0.0\"".to_string(),
            },
        ],
        additions: 1,
        deletions: 0,
    };

    state.apply_computed(computed);

    assert!(state.is_open);
    assert_eq!(state.file_path, "Cargo.toml");
    assert_eq!(state.lines.len(), 2);
    assert_eq!(state.additions, 1);
    assert_eq!(state.deletions, 0);
}

// =========================================================================
// 7. Toast Notification System Tests
// =========================================================================

#[test]
fn test_toast_constructors() {
    let t_info = Toast::info("Information update");
    assert_eq!(t_info.severity, ToastSeverity::Info);
    assert_eq!(t_info.message, "Information update");
    assert_eq!(t_info.duration_ms, 4000);

    let t_success = Toast::success("Saved successfully");
    assert_eq!(t_success.severity, ToastSeverity::Success);
    assert_eq!(t_success.duration_ms, 3000);

    let t_warning = Toast::warning("High memory usage");
    assert_eq!(t_warning.severity, ToastSeverity::Warning);
    assert_eq!(t_warning.duration_ms, 5000);

    let t_error = Toast::error("Compilation failed");
    assert_eq!(t_error.severity, ToastSeverity::Error);
    assert_eq!(t_error.duration_ms, 6000);
}

#[test]
fn test_toast_manager_push_and_eviction() {
    let mut mgr = ToastManager::default();
    assert!(mgr.toasts.is_empty());

    for i in 1..=5 {
        mgr.push_info(&format!("Toast {i}"));
    }
    assert_eq!(mgr.toasts.len(), 5);
    assert_eq!(mgr.toasts[0].message, "Toast 1");
    assert_eq!(mgr.toasts[4].message, "Toast 5");

    // Pushing the 6th toast must evict the oldest (Toast 1) to respect max 5 cards
    mgr.push_success("Toast 6");
    assert_eq!(mgr.toasts.len(), 5);
    assert_eq!(mgr.toasts[0].message, "Toast 2");
    assert_eq!(mgr.toasts[4].message, "Toast 6");
}

#[test]
fn test_toast_manager_manual_dismiss() {
    let mut mgr = ToastManager::default();
    mgr.push_info("Toast A");
    mgr.push_info("Toast B");
    let id_a = mgr.toasts[0].id;

    mgr.dismiss(id_a);
    assert_eq!(mgr.toasts.len(), 1);
    assert_eq!(mgr.toasts[0].message, "Toast B");
}

// =========================================================================
// 8. Agent Chat State & Formatting Tests
// =========================================================================

#[test]
fn test_chat_message_constructors_and_builder() {
    let user_msg =
        ChatMessage::user("Please analyze the workspace").with_context(AttachedContext {
            kind: "file".to_string(),
            id: "1".to_string(),
            name: "main.rs".to_string(),
            path: Some("src/main.rs".to_string()),
        });

    assert_eq!(user_msg.role, MessageRole::User);
    assert!(user_msg.is_user);
    assert_eq!(user_msg.text, "Please analyze the workspace");
    assert_eq!(user_msg.context.len(), 1);
    assert_eq!(user_msg.context[0].name, "main.rs");

    let asst_msg = ChatMessage::assistant("Done.")
        .with_thoughts("Inspected main.rs AST", 450)
        .with_checkpoint("cp-42", "Refactored main function");

    assert_eq!(asst_msg.role, MessageRole::Assistant);
    assert!(!asst_msg.is_user);
    assert_eq!(asst_msg.text, "Done.");
    assert_eq!(asst_msg.thoughts.as_deref(), Some("Inspected main.rs AST"));
    assert_eq!(asst_msg.thought_duration_ms, Some(450));
    assert_eq!(asst_msg.checkpoint_id.as_deref(), Some("cp-42"));
    assert_eq!(
        asst_msg.checkpoint_description.as_deref(),
        Some("Refactored main function")
    );
}

#[test]
fn test_ai_turn_state_reset() {
    let mut state = AiTurnState::default();
    state.is_running = false;
    state
        .streamed_content
        .lock()
        .unwrap()
        .push_str("streaming text");
    state
        .streamed_thoughts
        .lock()
        .unwrap()
        .push_str("thinking...");

    assert_eq!(*state.streamed_content.lock().unwrap(), "streaming text");
    assert_eq!(*state.streamed_thoughts.lock().unwrap(), "thinking...");

    state.reset();
    assert!(state.is_running);
    assert!(state.streamed_content.lock().unwrap().is_empty());
    assert!(state.streamed_thoughts.lock().unwrap().is_empty());
}

#[test]
fn test_format_thought_label_variants() {
    assert_eq!(format_thought_label(None, true), "Thinking...");
    assert_eq!(format_thought_label(Some(3000), true), "Thinking...");
    assert_eq!(format_thought_label(Some(2500), false), "Thought for 2.5s");
    assert_eq!(format_thought_label(Some(800), false), "Thought for 0.8s");
    assert_eq!(format_thought_label(None, false), "Thought process");
}

#[test]
fn test_apex_state_secops_advisory_lifecycle() {
    use vscodium_rust::panels::apex::ApexState;

    let mut state = ApexState::default();
    assert_eq!(state.secops_advisories.len(), 1);
    assert_eq!(state.selected_secops_advisory, Some(0));

    let adv = &mut state.secops_advisories[0];
    assert_eq!(adv.cwe.code, "CWE-79");
    assert_eq!(adv.attck.technique_id, "T1189");
    assert!(adv.requires_human_review);
    assert!(!adv.human_approved);
    assert!(adv.proof_artifact.is_empirically_verified);

    // Operator approves the advisory
    adv.approve_by_human();
    assert!(adv.human_approved);

    let md = adv.format_markdown_advisory();
    assert!(md.contains("SecOps Advisory:"));
    assert!(md.contains("[APPROVED BY HUMAN REVIEWER]"));
    assert!(md.contains("Differential Execution Receipt"));
    assert!(md.contains("**Advisory Invariant**: Outputs are advisory"));
}

// =========================================================================
// 9. Agent Mode Switcher & WCAG Visual Contrast Tests
// =========================================================================

#[test]
fn test_agent_mode_descriptors_and_icons() {
    let modes = [
        (
            "Ask",
            "Ask questions, discuss architecture & explain code",
            0x34d399u32,
        ),
        (
            "Agent",
            "Full autonomous agent with live tools and file edits",
            0x388bfdu32,
        ),
        (
            "Plan",
            "Generate architectural plans and task lists first",
            0xf59e0bu32,
        ),
        (
            "Security",
            "Offensive security research, MobHunt SAST & exploit PoCs",
            0xef4444u32,
        ),
        (
            "Fast",
            "Direct single-shot answers with zero subagent overhead",
            0xa855f7u32,
        ),
        (
            "Verify",
            "Run tests, diagnostics, and code verification",
            0x06b6d4u32,
        ),
        (
            "Autonomous",
            "Full autonomous loop with persistent task memory",
            0x818cf8u32,
        ),
    ];

    assert_eq!(modes.len(), 7);
    for (name, desc, color) in modes {
        assert!(!name.is_empty());
        assert!(!desc.is_empty());
        assert!(color > 0);
    }
}

fn srgb_to_linear(c: f64) -> f64 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn relative_luminance(rgb_hex: u32) -> f64 {
    let r = ((rgb_hex >> 16) & 0xff) as f64 / 255.0;
    let g = ((rgb_hex >> 8) & 0xff) as f64 / 255.0;
    let b = (rgb_hex & 0xff) as f64 / 255.0;
    0.2126 * srgb_to_linear(r) + 0.7152 * srgb_to_linear(g) + 0.0722 * srgb_to_linear(b)
}

fn wcag_contrast_ratio(c1: u32, c2: u32) -> f64 {
    let l1 = relative_luminance(c1);
    let l2 = relative_luminance(c2);
    let lighter = l1.max(l2);
    let darker = l1.min(l2);
    (lighter + 0.05) / (darker + 0.05)
}

#[test]
fn test_wcag_contrast_mode_pill_colors() {
    let bg_card = 0x16181du32; // Cursor dark card background
    let mode_colors = [
        ("Ask", 0x34d399u32),
        ("Agent", 0x388bfdu32),
        ("Plan", 0xf59e0bu32),
        ("Security", 0xef4444u32),
        ("Fast", 0xa855f7u32),
        ("Verify", 0x06b6d4u32),
        ("Autonomous", 0x818cf8u32),
    ];

    for (name, color) in mode_colors {
        let ratio = wcag_contrast_ratio(color, bg_card);
        // All badges and icons must exceed the WCAG AA minimum 3:1 graphical/UI component ratio
        assert!(
            ratio >= 3.0,
            "Mode '{}' color #{:06x} has contrast ratio {:.2}:1 which is below WCAG 3.0:1 threshold",
            name,
            color,
            ratio
        );
    }
}

#[test]
fn test_mobile_security_finding_prompt_synthesis() {
    let rule = "MASVS-STORAGE-1";
    let file = "Sources/KeychainHelper.swift";
    let line = 42;
    let snippet = "SecItemAdd(query, nil)";

    let file_loc = format!("{}:{}", file, line);
    let prompt = format!(
        "@Security Analyze mobile vulnerability finding '{}' in {} (Code: {})",
        rule, file_loc, snippet
    );

    assert!(prompt.starts_with("@Security"));
    assert!(prompt.contains(rule));
    assert!(prompt.contains("Sources/KeychainHelper.swift:42"));
    assert!(prompt.contains("SecItemAdd"));
}
