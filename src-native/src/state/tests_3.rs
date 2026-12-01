use super::*;

#[test]
fn test_workspace_session_serialization_and_restore() {
    let session = WorkspaceSession {
        open_tabs: vec![
            OpenTabSession {
                path: "src/main.rs".to_string(),
                cursor_row: 10,
                cursor_col: 4,
                scroll_row: 5,
                is_pinned: true,
            },
            OpenTabSession {
                path: "Cargo.toml".to_string(),
                cursor_row: 2,
                cursor_col: 0,
                scroll_row: 0,
                is_pinned: false,
            },
        ],
        workspace_root: Some(std::path::PathBuf::from(".")),
        active_tab_idx: Some(1),
        secondary_open_tabs: vec![],
        secondary_active_tab_idx: None,
        is_split_editor: false,
        split_horizontal: false,
        left_sidebar_open: true,
        right_sidebar_open: false,
        iphone_preview_open: true,
        bottom_panel_open: true,
        sidebar_width: 280.0,
        right_sidebar_width: 350.0,
        iphone_preview_width: 380.0,
        bottom_panel_height: 250.0,
        vision_chat_enabled: false,
        active_activity: ActivityTab::Search,
        active_right_tab: RightSidebarTab::AgentStudio,
        active_bottom_tab: BottomPanelTab::Problems,
    };

    let json = serde_json::to_string_pretty(&session).expect("Serialize session");
    let restored: WorkspaceSession = serde_json::from_str(&json).expect("Deserialize session");

    assert_eq!(restored.open_tabs.len(), 2);
    assert_eq!(restored.open_tabs[0].path, "src/main.rs");
    assert_eq!(restored.open_tabs[0].cursor_row, 10);
    assert_eq!(restored.open_tabs[0].cursor_col, 4);
    assert_eq!(restored.open_tabs[0].scroll_row, 5);
    assert_eq!(restored.active_tab_idx, Some(1));
    assert_eq!(restored.sidebar_width, 280.0);
    assert_eq!(restored.bottom_panel_height, 250.0);
    assert_eq!(restored.active_activity, ActivityTab::Search);
    assert_eq!(restored.active_bottom_tab, BottomPanelTab::Problems);
    assert!(!restored.right_sidebar_open);
    assert!(restored.bottom_panel_open);
}

#[test]
fn test_workspace_session_save_and_load_roundtrip() {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let temp_dir = std::env::temp_dir().join(format!(
        "vscodium_test_session_{}_{}",
        std::process::id(),
        nanos
    ));
    let _ = std::fs::create_dir_all(&temp_dir);
    let session_file = temp_dir.join("test_session.json");

    let mut state = HadesNativeState::new();
    state.layout.sidebar_width = 310.0;
    state.layout.right_sidebar_width = 390.0;
    state.layout.bottom_height = 275.0;
    state.set_activity(ActivityTab::SourceControl);
    state.set_bottom_tab(BottomPanelTab::Output);

    // Save session directly to temp file
    state.save_session_to(&session_file);
    assert!(session_file.exists());

    // Load session back into fresh state
    let mut fresh = HadesNativeState::new();
    let restored = fresh.load_session_from(&session_file);
    assert!(restored);
    assert_eq!(fresh.layout.sidebar_width, 310.0);
    assert_eq!(fresh.layout.right_sidebar_width, 390.0);
    assert_eq!(fresh.layout.bottom_height, 275.0);
    assert_eq!(fresh.layout.activity, ActivityTab::SourceControl);
    assert_eq!(fresh.layout.bottom_tab, BottomPanelTab::Output);

    let _ = std::fs::remove_file(&session_file);
    let _ = std::fs::remove_dir(&temp_dir);
}

#[test]
fn test_tab_pinning_lifecycle_and_persistence() {
    let mut state = HadesNativeState::new();
    let temp_dir = std::env::temp_dir().join(format!(
        "vscodium_test_pin_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let _ = std::fs::create_dir_all(&temp_dir);
    state.session_dir = Some(temp_dir.clone());
    state.editor.tabs.clear();
    state.editor.tabs.push(OpenTab::new(
        "src/main.rs".to_string(),
        "main.rs".to_string(),
        "fn main() {}".to_string(),
    ));
    state.editor.tabs.push(OpenTab::new(
        "src/lib.rs".to_string(),
        "lib.rs".to_string(),
        "pub fn run() {}".to_string(),
    ));
    assert!(!state.editor.tabs[0].is_pinned);
    assert!(!state.editor.tabs[1].is_pinned);

    state.pin_tab(0);
    assert!(state.editor.tabs[0].is_pinned);
    assert!(!state.editor.tabs[1].is_pinned);

    state.toggle_pin_tab(1);
    assert!(state.editor.tabs[1].is_pinned);

    state.unpin_tab(0);
    assert!(!state.editor.tabs[0].is_pinned);
    assert!(state.editor.tabs[1].is_pinned);

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_ternary_bonsai_resolution_and_routing() {
    // Test all name variants recognize as ternary bonsai
    let variants = [
        "Ternary-Bonsai-27B-Abliterated-LowDeg-Q2_0.gguf",
        "Ternary Bonsai 27B Abliterated",
        "user.Ternary-Bonsai-27B-Abliterated-LowDeg-GGUF-Q2_0",
        "Hikari07jp/Ternary-Bonsai-27B-Abliterated-LowDeg-GGUF",
        "ternary bonsai",
        "bonsai",
    ];

    for v in &variants {
        assert!(
            HadesNativeState::is_ternary_bonsai(v),
            "variant '{v}' should be recognized as ternary bonsai"
        );
        let resolved = HadesNativeState::resolve_ai_model_id(v);
        assert_eq!(
            resolved, "Ternary-Bonsai-27B-Abliterated-LowDeg-Q2_0.gguf",
            "variant '{v}' should resolve to canonical GGUF name"
        );
    }

    // Test that resolve_ai_provider_and_url always routes Ternary Bonsai to Kortex on 8001
    let state = HadesNativeState::new();
    for v in &variants {
        let (provider, url) = state.resolve_ai_provider_and_url(v);
        assert_eq!(provider, "kortex", "provider for '{v}' must be kortex");
        assert_eq!(
            url,
            Some("http://127.0.0.1:8001".to_string()),
            "inference url for '{v}' must be http://127.0.0.1:8001"
        );
    }
}

/// Asserts `tartarus_0.5b_reflex_merged-Q8_0.gguf` is present on disk.
/// That is a model download, not a code property. Run with
/// `cargo test -- --ignored` on a machine that has the weights.
#[test]
#[ignore = "requires the tartarus 0.5b gguf to be present on disk"]
fn test_tartarus_model_resolution_and_file_location() {
    let variants = [
        "Tartarus",
        "tartarus",
        "tartarus 0.5b",
        "Tartarus Reflex",
        "tartarus_0.5b_reflex_merged",
        "tartarus_0.5b_reflex_merged-Q8_0.gguf",
    ];

    for v in &variants {
        let resolved = HadesNativeState::resolve_ai_model_id(v);
        assert_eq!(
            resolved, "tartarus_0.5b_reflex_merged-Q8_0.gguf",
            "variant '{v}' should resolve to canonical GGUF name"
        );
    }

    let state = HadesNativeState::new();
    for v in &variants {
        let (provider, url) = state.resolve_ai_provider_and_url(v);
        assert_eq!(provider, "kortex", "provider for '{v}' must be kortex");
        assert_eq!(
            url,
            Some("http://127.0.0.1:8001".to_string()),
            "inference url for '{v}' must be http://127.0.0.1:8001"
        );
    }

    // Test locate_local_model_file on Tartarus model
    let found = state.locate_local_model_file("tartarus_0.5b_reflex_merged-Q8_0.gguf");
    assert!(
        found.is_some(),
        "tartarus_0.5b_reflex_merged-Q8_0.gguf should be found on disk"
    );
    assert!(found.unwrap().is_file());
}

#[test]
fn test_escha_model_resolution_and_file_location() {
    let variants = [
        "Escha",
        "escha",
        "escha 35b",
        "Escha 35B Abliterated",
        "Escha 35B Abliterated (Qwen3.6-35B-A3B ROCmFP2)",
        "Qwen3.6-35B-A3B-Escha-W2-ROCmFP2.gguf",
    ];

    for v in &variants {
        let resolved = HadesNativeState::resolve_ai_model_id(v);
        assert_eq!(
            resolved, "Qwen3.6-35B-A3B-Escha-W2-ROCmFP2.gguf",
            "variant '{v}' should resolve to canonical GGUF name"
        );
    }

    let mut state = HadesNativeState::new();
    state.inference.backend = "kortex".to_string();
    let (provider, url) =
        state.resolve_ai_provider_and_url("Qwen3.6-35B-A3B-Escha-W2-ROCmFP2.gguf");
    assert_eq!(provider, "kortex");
    assert_eq!(url, Some("http://127.0.0.1:8001".to_string()));

    // Also test Lemonade routing when backend is explicitly lemonade
    state.inference.backend = "lemonade".to_string();
    state.inference.server_running = false;
    let (provider_lem, url_lem) =
        state.resolve_ai_provider_and_url("Qwen3.6-35B-A3B-Escha-W2-ROCmFP2.gguf");
    assert_eq!(provider_lem, "lemonade");
    assert_eq!(url_lem, Some("http://127.0.0.1:13305".to_string()));

    // Test locate_local_model_file on the Escha model. This is
    // environment-coupled (the GGUF is a multi-GB download that most
    // contributors and CI won't have), so only assert file validity when it
    // is actually installed — the resolution/routing logic above is what
    // this test guarantees everywhere.
    match state.locate_local_model_file("Qwen3.6-35B-A3B-Escha-W2-ROCmFP2.gguf") {
        Some(found) => assert!(found.is_file()),
        None => {
            eprintln!("[skip] Escha GGUF not present on disk; skipping file-location assertion")
        }
    }
}

#[test]
fn test_block_outbound_network_forces_local_backend() {
    let mut state = HadesNativeState::new();
    state.set_cloud_agent_model("gpt-4o", "openai");
    let (p, _) = state.resolve_ai_provider_and_url("gpt-4o");
    assert_eq!(p, "openai");

    // Security policy overrides even an explicitly-selected cloud provider.
    state.settings.block_outbound_network = true;
    state.inference.backend = "lemonade".to_string();
    state.inference.server_running = false;
    let (p, url) = state.resolve_ai_provider_and_url("gpt-4o");
    assert_eq!(p, "lemonade");
    assert_eq!(url.as_deref(), Some("http://127.0.0.1:13305"));

    // A kortex-backed local setup prefers the 8001 route.
    state.inference.backend = "kortex".to_string();
    state.inference.server_running = true;
    let (p, url) = state.resolve_ai_provider_and_url("gpt-4o");
    assert_eq!(p, "kortex");
    assert_eq!(url.as_deref(), Some("http://127.0.0.1:8001"));
}

#[test]
fn test_purge_conversation_cache_removes_aim_and_clears_threads() {
    let temp_dir = std::env::temp_dir().join(format!(
        "vscodium_test_purge_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let aim_dir = temp_dir.join(".aim");
    let _ = std::fs::create_dir_all(&aim_dir);
    let _ = std::fs::write(aim_dir.join("session.aim"), b"{}");
    let _ = std::fs::write(aim_dir.join("keep.txt"), b"x");

    let mut state = HadesNativeState::new();
    state.workspace.root = temp_dir.clone();
    state.workspace.is_open = true;
    state.chat.messages.push(ChatMessage::user("hello"));

    let removed = state.purge_conversation_cache();
    assert_eq!(removed, 1, "one .aim file should be purged");
    assert!(!aim_dir.join("session.aim").exists());
    assert!(aim_dir.join("keep.txt").exists(), "non-.aim files stay");
    assert!(state.chat.messages.is_empty());

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_workspace_workflows_and_rules_scan() {
    let temp_dir = std::env::temp_dir().join(format!(
        "vscodium_test_wf_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let wf_dir = temp_dir.join(".agents").join("workflows");
    let rules_dir = temp_dir.join(".agents").join("rules");
    let _ = std::fs::create_dir_all(&wf_dir);
    let _ = std::fs::create_dir_all(&rules_dir);
    let _ = std::fs::write(
        wf_dir.join("deploy.md"),
        "# Deploy Pipeline\n- step one\n- step two\n- step three\n",
    );
    let _ = std::fs::write(rules_dir.join("style.md"), "# House Style\n");

    let mut state = HadesNativeState::new();
    state.workspace.root = temp_dir.clone();
    state.workspace.is_open = true;

    let workflows = state.workspace_workflows();
    assert_eq!(workflows.len(), 1);
    assert_eq!(workflows[0].0, "deploy");
    assert_eq!(workflows[0].1, "Deploy Pipeline");
    assert_eq!(workflows[0].2, 3, "three '- ' steps counted");

    let rules = state.workspace_rules();
    assert_eq!(rules.len(), 1);
    assert!(rules[0].0.ends_with("style.md"));
    assert_eq!(rules[0].1, "House Style");

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_sync_perplexity_research_query_cleaning() {
    assert!(HadesNativeState::sync_perplexity_research("@Web   ").is_none());
    assert!(HadesNativeState::sync_perplexity_research("   ").is_none());
    assert!(HadesNativeState::sync_perplexity_research("@Perplexity").is_none());
}

#[test]
fn test_agent_mode_switching() {
    let mut state = HadesNativeState::new();
    let modes = [
        "Ask",
        "Agent",
        "Plan",
        "Security",
        "Fast",
        "Verify",
        "Autonomous",
    ];
    for mode in modes {
        state.set_agent_mode(mode);
        assert_eq!(state.models.agent_mode, mode);
    }
}

#[test]
fn test_agent_model_routing_lemonade_preservation() {
    let mut state = HadesNativeState::new();
    state.inference.backend = "lemonade".to_string();

    // Selecting a GGUF / Tartarus model must not force kortex when user chose lemonade
    state.set_agent_model("tartarus_0.5b_reflex_merged-Q8_0.gguf");
    assert_eq!(state.inference.backend, "lemonade");

    let (provider, url) =
        state.resolve_ai_provider_and_url("tartarus_0.5b_reflex_merged-Q8_0.gguf");
    assert_eq!(provider, "lemonade");
    assert_eq!(url.as_deref(), Some("http://127.0.0.1:13305"));

    // Switching to another model must not get misrouted to kortex:8001 via stale kortex_selected_model
    state.set_agent_model("Qwen3.5-4B-GGUF-Q5_K_M");
    let (provider2, url2) = state.resolve_ai_provider_and_url("Qwen3.5-4B-GGUF-Q5_K_M");
    assert_eq!(provider2, "lemonade");
    assert_eq!(url2.as_deref(), Some("http://127.0.0.1:13305"));
}

#[test]
fn test_cross_platform_local_model_search_roots() {
    let root = std::path::Path::new("/tmp/test_workspace");
    let roots = HadesNativeState::local_model_search_roots(root);
    assert!(
        !roots.is_empty(),
        "local model search roots should never be empty"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn test_macos_system_wide_lemonade_hub_is_searched() {
    // Lemonade's macOS installer is system-wide and keeps its Hugging Face
    // hub outside the user's home, so a model pulled through it is invisible
    // to every per-user root. Asserting on the path, not on the disk, so the
    // test means the same on a machine without Lemonade installed.
    let roots = HadesNativeState::local_model_search_roots(std::path::Path::new("/tmp"));
    let expected = std::path::PathBuf::from("/Library/Application Support/lemonade/hub");
    assert!(
        roots.contains(&expected),
        "the system-wide Lemonade hub must be searched; roots were {roots:?}"
    );
}

#[test]
fn test_dynamic_end_user_model_discovery_and_location() {
    let temp_dir = std::env::temp_dir().join(format!(
        "vscodium_test_models_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let models_dir = temp_dir.join("models");
    let _ = std::fs::create_dir_all(&models_dir);
    let custom_model = models_dir.join("user-downloaded-coder-7b-q4_k_m.gguf");
    let _ = std::fs::write(&custom_model, b"GGUF");

    let mut scanned = Vec::new();
    HadesNativeState::scan_dir_for_gguf(&temp_dir, &mut scanned, 0, 2);
    assert!(
        scanned.contains(&"user-downloaded-coder-7b-q4_k_m.gguf".to_string()),
        "user downloaded model should be found in models dir"
    );

    let mut state = HadesNativeState::new();
    state.workspace.root = temp_dir.clone();
    state.workspace.is_open = true;

    let located = state.locate_local_model_file("user-downloaded-coder-7b-q4_k_m.gguf");
    assert!(located.is_some(), "user downloaded model must be locatable");
    assert_eq!(located.unwrap(), custom_model);

    let _ = std::fs::remove_dir_all(&temp_dir);
}
