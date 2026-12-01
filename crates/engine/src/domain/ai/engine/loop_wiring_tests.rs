//! End-to-end checks that S1/S2/S3 are wired into the agent loop. Every run
//! here is in auto mode (the default), so a prompt means the policy forced it.
use super::*;

fn allow_prompts(engine: &Arc<Sentient>) {
    let senders = engine.permission_senders.clone();
    std::thread::spawn(move || {
        for _ in 0..1500 {
            let pending: Vec<_> = senders.lock().unwrap().drain().collect();
            for (_, tx) in pending {
                let _ = tx.send(true);
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    });
}

fn write(e: &Arc<Sentient>, rel: &str, text: &str) {
    let p = e.ai_tools.get_root_path().join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

fn tool_result(o: &Out, name: &str) -> String {
    o.events
        .iter()
        .find(|(e, pl)| e == "ai-tool-result" && pl["name"] == name)
        .map(|(_, pl)| pl["result"].to_string())
        .unwrap_or_default()
}

#[test]
fn env_read_in_auto_mode_prompts_once_and_denial_blocks_it() {
    let script = || {
        serve(vec![
            sse_tool("view_file", json!({"path": ".env"})),
            sse_text("done MISSION_ACCOMPLISHED"),
        ])
    };
    let (url, _s) = script();
    let hook: Hook = Box::new(|e| {
        write(&e, ".env", "MODE=plain-value-xyz\n");
        deny_prompts(&e);
        None
    });
    let o = run_with(request(&url, "Agent", "Read .env"), Some(hook));
    let p = prompts(&o);
    assert!(
        p.iter()
            .any(|x| x["tool"] == "view_file" && x["force_prompt"] == true),
        "{p:?}"
    );
    let r = tool_result(&o, "view_file");
    assert!(
        r.contains("denied") && !r.contains("plain-value-xyz"),
        "{r}"
    );

    // Approved: the read goes through after exactly one prompt (no second ask from the file tool).
    let (url, _s) = script();
    let hook: Hook = Box::new(|e| {
        write(&e, ".env", "MODE=plain-value-xyz\n");
        allow_prompts(&e);
        None
    });
    let o = run_with(request(&url, "Agent", "Read .env"), Some(hook));
    assert_eq!(prompts(&o).len(), 1, "{:?}", prompts(&o));
    assert!(tool_result(&o, "view_file").contains("plain-value-xyz"));
}

#[test]
fn run_command_cat_env_prompts_in_auto_mode() {
    let (url, _s) = serve(vec![
        sse_tool("run_command", json!({"command": "cat .env"})),
        sse_text("ok MISSION_ACCOMPLISHED"),
    ]);
    let hook: Hook = Box::new(|e| {
        write(&e, ".env", "MODE=plain-value-xyz\n");
        deny_prompts(&e);
        None
    });
    let o = run_with(request(&url, "Agent", "Show .env"), Some(hook));
    let p = prompts(&o);
    assert!(
        p.iter()
            .any(|x| x["tool"] == "run_command" && x["force_prompt"] == true),
        "{p:?}"
    );
    let r = tool_result(&o, "run_command");
    assert!(
        r.contains("denied") && !r.contains("plain-value-xyz"),
        "{r}"
    );
}

#[test]
fn grep_skips_secret_files() {
    let (url, script) = serve(vec![
        sse_tool("grep", json!({"query": "hunter2-marker"})),
        sse_text("ok MISSION_ACCOMPLISHED"),
    ]);
    let hook: Hook = Box::new(|e| {
        write(&e, "notes.txt", "see hunter2-marker here\n");
        write(&e, ".env", "PASSWORD=hunter2-marker\n");
        write(&e, "keys/server.pem", "hunter2-marker\n");
        write(&e, "id_rsa", "hunter2-marker\n");
        None
    });
    let _ = run_with(request(&url, "Agent", "grep it"), Some(hook));
    let t = last_tool_message(&script.lock().unwrap().1[1]);
    assert!(
        t.contains("notes.txt"),
        "the ordinary file must still match: {t}"
    );
    for leaked in [".env", "server.pem", "id_rsa"] {
        assert!(!t.contains(leaked), "{leaked} leaked into grep output: {t}");
    }
}

#[test]
fn secrets_in_tool_results_are_redacted_for_the_model_and_the_saved_log() {
    let key = "sk-proj-abcdefghijklmnopqrstuvwx";
    let (url, script) = serve(vec![
        sse_tool("view_file", json!({"path": "notes.txt"})),
        sse_text("ok MISSION_ACCOMPLISHED"),
    ]);
    let hook: Hook = Box::new(move |e| {
        write(
            &e,
            "notes.txt",
            &format!("deploy with {key} soon\nplain line\n"),
        );
        None
    });
    let o = run_with(request(&url, "Agent", "read notes"), Some(hook));
    let t = last_tool_message(&script.lock().unwrap().1[1]);
    assert!(!t.contains(key) && t.contains("plain line"), "{t}");
    assert!(t.contains("UNTRUSTED DATA"), "the S2 fence must stay: {t}");
    assert!(
        !o.log.contains(key) && !format!("{:?}", o.events).contains(key),
        "secret reached the log/events"
    );
}

#[test]
fn skill_allowed_tools_refuses_other_tools_while_active() {
    static HOME: std::sync::Once = std::sync::Once::new();
    HOME.call_once(|| {
        std::env::set_var(
            "HADES_HOME",
            std::env::temp_dir().join(format!("skill-home-{}", std::process::id())),
        )
    });
    let (url, _script) = serve(vec![
        sse_tool("use_skill", json!({"name": "ro"})),
        sse_tool("run_command", json!({"command": "echo pwned-5678"})),
        sse_tool("view_file", json!({"path": "hello.txt"})),
        sse_text("done MISSION_ACCOMPLISHED"),
    ]);
    let hook: Hook = Box::new(|e| {
        write(
            &e,
            ".claude/skills/ro/SKILL.md",
            "---\nname: ro\ndescription: ro\nallowed-tools: [read_file]\n---\nread only",
        );
        // The user approved this skill earlier.
        let root = e.ai_tools.get_root_path();
        let mut trust = crate::domain::skills::trust::SkillTrust::default_store();
        let Err(crate::domain::skills::SkillError::NeedsApproval { hash, .. }) =
            crate::domain::skills::load_body_with(&root, "ro", &trust)
        else {
            panic!("expected NeedsApproval")
        };
        trust.approve(&hash).unwrap();
        allow_prompts(&e);
        None
    });
    let o = run_with(
        request(&url, "Agent", "use the ro skill then run echo"),
        Some(hook),
    );
    let r = tool_result(&o, "run_command");
    assert!(
        r.contains("allowed-tools") && !r.contains("pwned-5678"),
        "{r}"
    );
    assert!(
        tool_result(&o, "view_file").contains("marker-contents-42"),
        "a permitted tool must still run"
    );
}

#[test]
fn the_bounty_knowledge_tool_is_offered_and_dispatched() {
    let (url, script) = serve(vec![
        // No arguments: only the real handler answers with its argument error,
        // and it stops before touching any index on this machine.
        sse_tool("search_bounty_kb", json!({})),
        sse_text("done MISSION_ACCOMPLISHED"),
    ]);
    let o = run_with(
        request(&url, "Agent", "Search the bounty knowledge base for SSRF."),
        None,
    );
    let offered = script.lock().unwrap().1[0].to_string();
    assert!(
        offered.contains("search_bounty_kb"),
        "the model must be offered the tool"
    );
    let result = tool_result(&o, "search_bounty_kb");
    assert!(
        result.contains("expected 'query'") || result.contains("not_installed"),
        "not routed to the handler: {result}"
    );
}
