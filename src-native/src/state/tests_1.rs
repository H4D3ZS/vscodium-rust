use super::*;

/// A scheduled run is not something to create from a half-filled form, so
/// the draft validates before anything is persisted.
#[test]
fn an_automation_draft_is_validated_before_it_is_saved() {
    use ::engine::domain::services::automation::Schedule;
    let mut state = HadesNativeState::new();
    // Point persistence at a temp dir so the test never touches the real
    // automations file.
    let dir = std::env::temp_dir().join(format!("auto-draft-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    state.session_dir = Some(dir.clone());
    state.automation.list.clear();

    // Nothing filled in.
    state.automation.draft_name.clear();
    state.automation.draft_prompt.clear();
    assert!(state
        .add_automation_from_draft()
        .unwrap_err()
        .contains("name"));

    state.automation.draft_name = "digest".into();
    assert!(state
        .add_automation_from_draft()
        .unwrap_err()
        .to_lowercase()
        .contains("what the agent should do"));

    state.automation.draft_prompt = "summarise the day".into();
    state.automation.draft_schedule = "whenever".into();
    assert!(state.add_automation_from_draft().is_err(), "bad schedule");
    assert!(state.automation.list.is_empty(), "nothing was saved");

    // A valid draft lands and clears the form.
    state.automation.draft_schedule = "daily 09:00".into();
    state.add_automation_from_draft().unwrap();
    assert_eq!(state.automation.list.len(), 1);
    assert_eq!(state.automation.list[0].name, "digest");
    assert_eq!(
        state.automation.list[0].schedule,
        Schedule::DailyAt { hour: 9, minute: 0 }
    );
    assert!(state.automation.draft_name.is_empty(), "form was cleared");

    // Round-trips through disk.
    state.automation.list.clear();
    state.load_automations();
    assert_eq!(state.automation.list.len(), 1);

    let id = state.automation.list[0].id.clone();
    state.toggle_automation(&id);
    assert!(!state.automation.list[0].enabled);
    state.remove_automation(&id);
    assert!(state.automation.list.is_empty());

    let _ = std::fs::remove_dir_all(&dir);
}

/// Nothing may start a scheduled run on top of a turn the user is waiting
/// for, and a fired automation must not immediately re-fire.
#[test]
fn a_due_automation_fires_once_and_never_during_a_live_turn() {
    use ::engine::domain::services::automation::{Automation, Schedule};
    let mut state = HadesNativeState::new();
    let dir = std::env::temp_dir().join(format!("auto-due-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    state.session_dir = Some(dir.clone());

    let long_ago = crate::state::chat_store::now_secs() - 86_400;
    state.automation.list = vec![Automation::new(
        "digest",
        "summarise",
        Schedule::EveryMinutes { minutes: 30 },
        long_ago,
    )];

    // Busy: no scheduled run may barge in.
    state.chat.thinking = true;
    state.automation.checked_at = None;
    assert!(state.due_automation().is_none());

    // Idle: it fires, exactly once — the run is stamped before it starts so
    // a crashing automation cannot loop.
    state.chat.thinking = false;
    state.automation.checked_at = None;
    let fired = state.due_automation();
    assert!(fired.is_some(), "should have fired");
    state.automation.checked_at = None;
    assert!(state.due_automation().is_none(), "must not re-fire");

    let _ = std::fs::remove_dir_all(&dir);
}

/// Search hits are ranked, so reopening one has to go by id — selecting by
/// position would open whichever conversation happened to sit there.
#[test]
fn a_conversation_is_reopened_by_id_not_by_position() {
    let mut state = HadesNativeState::new();
    state.chat.threads.clear();
    for (i, title) in ["first", "second", "third"].iter().enumerate() {
        state.create_agent_thread();
        if let Some(t) = state.chat.threads.last_mut() {
            t.title = (*title).into();
            t.id = format!("id-{i}");
        }
    }
    let target = "id-1".to_string();
    assert!(state.select_agent_thread_by_id(&target));
    assert_eq!(state.chat.threads[state.chat.active_thread].id, target);
    assert!(!state.select_agent_thread_by_id("id-does-not-exist"));
}

#[test]
fn test_welcome_on_startup_preference_round_trips() {
    // Serialize + parse only: no HadesNativeState::new(), so this test never
    // touches the real ~/.vscodium-rust/settings.json.
    let truthy = crate::state::EditorPreferences {
        show_welcome_on_startup: true,
        ..crate::state::EditorPreferences::default()
    };
    let json = serde_json::to_string(&truthy).expect("serialize prefs");
    let parsed: crate::state::EditorPreferences = serde_json::from_str(&json).expect("parse prefs");
    assert!(parsed.show_welcome_on_startup);

    let falsy = crate::state::EditorPreferences {
        show_welcome_on_startup: false,
        ..crate::state::EditorPreferences::default()
    };
    let parsed2: crate::state::EditorPreferences =
        serde_json::from_str(&serde_json::to_string(&falsy).expect("serialize prefs"))
            .expect("parse prefs");
    assert!(!parsed2.show_welcome_on_startup);

    // Old settings files without the field still load (serde default = true).
    let legacy: crate::state::EditorPreferences =
        serde_json::from_str(r#"{"tab_size":4,"word_wrap":true,"minimap":true,"bracket_pairs":true,"indent_guides":true,"sticky_scroll":true,"format_on_save":false,"inlay_hints":true}"#)
            .expect("parse legacy prefs");
    assert!(legacy.show_welcome_on_startup);
}

#[test]
fn test_state_tabs_lifecycle() {
    let mut state = HadesNativeState::new();
    let initial_tabs = state.editor.tabs.len();

    // Create a temporary tab
    state.editor.tabs.push(OpenTab::new(
        "foo.rs".into(),
        "foo.rs".into(),
        "hello world".into(),
    ));
    let new_idx = state.editor.tabs.len() - 1;
    state.select_tab(new_idx);
    assert_eq!(state.editor.active_idx, Some(new_idx));
    assert_eq!(state.active_tab().unwrap().content(), "hello world");

    // Close tab
    state.close_tab(new_idx);
    assert_eq!(state.editor.tabs.len(), initial_tabs);
}

/// A model picked from a live BYOK listing must route to that provider —
/// never silently fall back to the local kortex/lemonade server.
#[test]
fn test_cloud_model_routing_explicit_provider() {
    let mut state = HadesNativeState::new();
    let temp_dir = std::env::temp_dir().join(format!(
        "vscodium_test_routing_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let _ = std::fs::create_dir_all(&temp_dir);
    state.session_dir = Some(temp_dir.clone());
    state.editor.tabs.clear();

    // No explicit provider: an unrecognized name falls to the local
    // backend (legacy behavior for hand-typed names).
    let (p, url) = state.resolve_ai_provider_and_url("my-custom-finetune");
    assert_eq!(p, "kortex");
    assert_eq!(url.as_deref(), Some("http://127.0.0.1:8001"));

    // Picking from a live BYOK listing records the provider explicitly.
    state.set_cloud_agent_model("my-custom-finetune", "openai");
    assert_eq!(state.models.agent_model, "my-custom-finetune");
    assert_eq!(state.models.provider.as_deref(), Some("openai"));
    let (p, url) = state.resolve_ai_provider_and_url("my-custom-finetune");
    assert_eq!(p, "openai");
    assert!(
        url.is_none(),
        "cloud providers carry no local inference_url"
    );

    // The request builder must pass the cloud id through verbatim.
    let model_id = match &state.models.provider {
        Some(_) => state.models.agent_model.clone(),
        None => HadesNativeState::resolve_ai_model_id(&state.models.agent_model),
    };
    assert_eq!(model_id, "my-custom-finetune");

    // Selecting a local model clears the explicit provider again.
    state.set_agent_model("Qwen3.5-4B-GGUF-Q5_K_M");
    assert!(state.models.provider.is_none());

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_keyed_cloud_providers() {
    let mut state = HadesNativeState::new();
    let temp_dir = std::env::temp_dir().join(format!(
        "vscodium_test_keyed_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let _ = std::fs::create_dir_all(&temp_dir);
    state.session_dir = Some(temp_dir.clone());
    state.editor.tabs.clear();

    // Neutralize any real keys stored on this machine so the test is
    // independent of developer state.
    state.models.anthropic_key.clear();
    state.models.openai_key.clear();
    state.models.gemini_key.clear();
    state.models.deepseek_key.clear();
    state.models.modelscope_key.clear();
    assert!(state.keyed_cloud_providers().is_empty());

    state.models.openai_key = "sk-test".into();
    state.models.anthropic_key = "sk-ant".into();
    let ids: Vec<&str> = state
        .keyed_cloud_providers()
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    assert_eq!(ids, vec!["anthropic", "openai"]);

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_close_agent_thread_bookkeeping() {
    let mut state = HadesNativeState::new();
    let temp_dir = std::env::temp_dir().join(format!(
        "vscodium_test_threads_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let _ = std::fs::create_dir_all(&temp_dir);
    state.session_dir = Some(temp_dir.clone());
    state.editor.tabs.clear();
    state.chat.threads.clear();

    let thread = |id: &str, texts: &[&str]| AgentThread {
        id: id.to_string(),
        title: id.to_string(),
        created_at: String::new(),
        messages: texts.iter().map(|t| ChatMessage::user(*t)).collect(),
        ..Default::default()
    };
    state.chat.threads.push(thread("a", &["a1", "a2"]));
    state.chat.threads.push(thread("b", &["b1", "b2"]));
    state.chat.threads.push(thread("c", &["c1", "c2"]));
    state.chat.threads.push(thread("d", &["d1", "d2"]));
    state.chat.active_thread = 1;
    state.chat.messages = state.chat.threads[1].messages.clone();

    // Close a thread AFTER the active one: nothing shifts.
    state.close_agent_thread(2);
    assert_eq!(state.chat.threads.len(), 3);
    assert_eq!(state.chat.active_thread, 1);
    assert_eq!(state.chat.threads[1].id, "b");

    // Close a thread BEFORE the active one: active index shifts down.
    state.close_agent_thread(0);
    assert_eq!(state.chat.threads.len(), 2);
    assert_eq!(state.chat.active_thread, 0);
    assert_eq!(state.chat.threads[0].id, "b");

    // Close the ACTIVE thread: live transcript resyncs to the remaining
    // thread instead of bleeding the removed one's messages.
    state.close_agent_thread(0);
    assert_eq!(state.chat.threads.len(), 1);
    assert_eq!(state.chat.threads[0].id, "d");
    assert_eq!(state.chat.messages.len(), 2);
    assert_eq!(state.chat.messages[0].text, "d1");

    // Closing the last thread resets it to a fresh conversation.
    state.close_agent_thread(0);
    assert_eq!(state.chat.threads.len(), 1);
    assert!(state.chat.threads[0].messages.is_empty());
    assert!(state.chat.messages.is_empty());

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_auto_save_mode_cycle_and_prefs() {
    let mode = AutoSaveMode::default();
    assert_eq!(mode, AutoSaveMode::Off);
    assert_eq!(mode.label(), "Off");
    let next = mode.next();
    assert_eq!(next, AutoSaveMode::AfterDelay);
    assert_eq!(next.label(), "After Delay");
    assert_eq!(next.next(), AutoSaveMode::Off);
}

#[test]
fn test_state_find_bar() {
    let mut state = HadesNativeState::new();
    assert!(!state.find.open);

    state.toggle_find_bar();
    assert!(state.find.open);

    // Put a tab with text to find
    state.editor.tabs.push(OpenTab::new(
        "test.rs".into(),
        "test.rs".into(),
        "fn foo() { foo(); }".into(),
    ));
    state.editor.active_idx = Some(state.editor.tabs.len() - 1);

    state.find.query = "foo".into();
    state.update_find_matches();
    assert_eq!(state.find.match_count, 2);
}

#[test]
fn test_state_hooks() {
    let mut state = HadesNativeState::new();
    let initial_len = state.agent_hooks.len();

    state.add_hook("*.rs", "lint rules");
    assert_eq!(state.agent_hooks.len(), initial_len + 1);

    let hook_id = state.agent_hooks.last().unwrap().id.clone();
    assert!(state.agent_hooks.last().unwrap().enabled);

    state.toggle_hook(&hook_id);
    assert!(
        !state
            .agent_hooks
            .iter()
            .find(|h| h.id == hook_id)
            .unwrap()
            .enabled
    );

    state.delete_hook(&hook_id);
    assert_eq!(state.agent_hooks.len(), initial_len);
}

#[test]
fn test_state_activity_and_sidebars() {
    let mut state = HadesNativeState::new();
    state.set_activity(ActivityTab::Search);
    assert_eq!(state.layout.activity, ActivityTab::Search);
    assert!(state.layout.left_open);

    // Setting same activity toggles sidebar closed
    state.set_activity(ActivityTab::Search);
    assert!(!state.layout.left_open);

    // Setting different activity opens it again
    state.set_activity(ActivityTab::Explorer);
    assert!(state.layout.left_open);
    assert_eq!(state.layout.activity, ActivityTab::Explorer);
}

#[test]
fn test_state_resizing() {
    let mut state = HadesNativeState::new();
    state.layout.sidebar_width = 260.0;
    state.layout.right_sidebar_width = 360.0;
    state.layout.bottom_height = 240.0;

    // Sidebar resizing
    state.resize_sidebar(50.0);
    assert_eq!(state.layout.sidebar_width, 310.0);
    state.resize_sidebar(-300.0); // clamped to min 160.0
    assert_eq!(state.layout.sidebar_width, 160.0);
    state.resize_sidebar(1000.0); // clamped to max 600.0
    assert_eq!(state.layout.sidebar_width, 600.0);

    // Right sidebar resizing
    state.resize_right_sidebar(100.0);
    assert_eq!(state.layout.right_sidebar_width, 460.0);
    state.resize_right_sidebar(-500.0); // clamped to min 220.0
    assert_eq!(state.layout.right_sidebar_width, 220.0);
    state.resize_right_sidebar(1000.0); // clamped to max 700.0
    assert_eq!(state.layout.right_sidebar_width, 700.0);

    // Bottom panel resizing
    state.resize_bottom_panel(60.0);
    assert_eq!(state.layout.bottom_height, 300.0);
    state.resize_bottom_panel(-400.0); // clamped to min 100.0
    assert_eq!(state.layout.bottom_height, 100.0);
    state.resize_bottom_panel(900.0); // clamped to max 600.0
    assert_eq!(state.layout.bottom_height, 600.0);
}

#[test]
fn test_state_extensions_integration() {
    let mut state = HadesNativeState::new();
    assert_eq!(state.extensions_category, 0); // Default to Marketplace
                                              // Marketplace results are empty until a real Open VSX search runs.
    assert!(state.vsx.marketplace_results.is_empty());

    // Switch categories
    state.extensions_category = 1; // Installed
    assert_eq!(state.extensions_category, 1);
    state.extensions_category = 2; // MCP
    assert_eq!(state.extensions_category, 2);
    state.extensions_category = 3; // Skills
    assert_eq!(state.extensions_category, 3);

    // Search query and hover fields
    state.vsx.search_query = "rust".to_string();
    assert_eq!(state.vsx.search_query, "rust");
    assert!(state.lang.hover_info.is_none());
}
