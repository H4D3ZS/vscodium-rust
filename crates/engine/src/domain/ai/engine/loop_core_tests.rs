use super::*;
use axum::http::StatusCode;
use serde_json::json;

#[test]
fn kortex_coding_modes_complete_a_native_tool_round_trip() {
    for mode in ["Agent", "Plan", "Fast", "Verify", "Autonomous"] {
        let (url, script) = serve(vec![
            sse_tool("view_file", json!({"path": "hello.txt"})),
            sse_text("The fixture says marker-contents-42. MISSION_ACCOMPLISHED"),
        ]);
        let mut req = request(&url, mode, "Read hello.txt and report its contents.");
        req.provider = "kortex".into();
        let reply = run(req).unwrap_or_else(|err| panic!("{mode}: {err}"));
        assert!(reply.contains("marker-contents-42"), "{mode}: {reply}");
        let (_, requests) = &*script.lock().unwrap();
        assert_eq!(requests.len(), 2, "{mode}");
        assert!(last_tool_message(&requests[1]).contains("marker-contents-42"), "{mode}");
        for payload in requests {
            assert!(payload["tools"].as_array().is_some_and(|tools| !tools.is_empty()), "{mode}");
            assert!(payload.get("grammar").is_none(), "{mode}");
        }
    }
}

#[test]
fn kortex_ask_sends_no_tool_definitions() {
    let (url, script) = serve(vec![sse_text("The answer is four.")]);
    let mut req = request(&url, "Ask", "What is two plus two?");
    req.provider = "kortex".into();
    req.tools = Some(vec![json!({"name": "view_file", "parameters": {"type": "object"}})]);
    assert!(run(req).unwrap().contains("The answer is four."));
    let (_, requests) = &*script.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert!(requests[0].get("tools").is_none());
    assert!(requests[0].get("grammar").is_none());
}

#[test]
fn kortex_ask_ignores_unsolicited_native_tool_calls() {
    let (url, script) = serve(vec![sse_tool("view_file", json!({"path": "hello.txt"}))]);
    let mut req = request(&url, "Ask", "What is two plus two?");
    req.provider = "kortex".into();
    let error = run(req).unwrap_err();
    assert!(error.to_string().contains("returned no reply"));
    assert_eq!(script.lock().unwrap().1.len(), 1);
}

#[test]
fn ask_uses_the_current_question_without_restoring_agent_history() {
    let (url, script) = serve(vec![sse_text("The editor uses a native UI.")]);
    let req = request(&url, "Ask", "What kind of UI does the editor have?");
    let hook: Hook = Box::new(|engine| {
        engine.conversation_state.blocking_lock().push(ChatMessage {
            role: "system".into(),
            content: Some(MessageContent::Text("OLD_AGENT_PLAN_MARKER".into())),
            ..Default::default()
        });
        None
    });
    let out = run_with(req, Some(hook));
    assert!(out.res.is_ok());
    let request = script.lock().unwrap().1[0].to_string();
    assert!(request.contains("What kind of UI does the editor have?"));
    assert!(request.contains("You have no tools in Ask mode."));
    assert!(!request.contains("OLD_AGENT_PLAN_MARKER"));
}

#[test]
fn ask_rejects_raw_tool_protocol_as_an_answer() {
    let (url, script) = serve(vec![sse_text(
        "<tool_call><function=write_to_file></function></tool_call>",
    )]);
    let error = run(request(&url, "Ask", "What does the editor do?")).unwrap_err();
    assert!(error.to_string().contains("instead of a text answer"));
    assert_eq!(script.lock().unwrap().1.len(), 1);
}

#[test]
fn kortex_ask_gets_workspace_note_evidence_without_tools() {
    let (url, script) = serve(vec![sse_text("See Design.md line 1.")]);
    let mut req = request(&url, "Ask", "What does [[Design]] say?");
    req.provider = "kortex".into();
    let hook: Hook = Box::new(|engine| {
        let root = engine.ai_tools.get_root_path();
        std::fs::write(root.join("Design.md"), "One source of record.").unwrap();
        None
    });
    assert!(run_with(req, Some(hook)).res.is_ok());
    let payload = &script.lock().unwrap().1[0];
    let text = payload["messages"].to_string();
    assert!(text.contains("UNTRUSTED reference material"));
    assert!(text.contains("L1: One source of record."));
    assert!(payload.get("tools").is_none());
}

#[test]
fn source_review_sends_only_the_selected_excerpt_to_one_local_request() {
    let reply = json!({"choices": [{"message":{"content":"No finding supported. See app.rs:L2."}}]});
    let (url, script) = serve(vec![reply.to_string()]);
    let mut req = request(&url, SOURCE_REVIEW_MODE, "Review [[app.rs#L2]]");
    req.provider = "kortex".into();
    req.tools = Some(vec![json!({"type":"function","function":{"name":"view_file"}})]);
    req.messages.insert(0, ChatMessage {
        role: "assistant".into(),
        content: Some(MessageContent::Text("STALE_AGENT_OUTPUT".into())),
        ..Default::default()
    });
    let hook: Hook = Box::new(|engine| {
        std::fs::write(engine.ai_tools.get_root_path().join("app.rs"), "UNSELECTED\nfn main() {}\n").unwrap();
        None
    });
    let out = run_with(req, Some(hook));
    assert!(out.res.unwrap().contains("No finding supported."));
    let (_, requests) = &*script.lock().unwrap();
    assert_eq!(requests.len(), 1);
    let payload = &requests[0];
    assert!(payload.get("tools").is_none() && payload.get("grammar").is_none());
    let messages = payload["messages"].to_string();
    assert!(messages.contains("L2: fn main() {}"));
    assert!(messages.contains("UNTRUSTED reference material"));
    assert!(!messages.contains("UNSELECTED") && !messages.contains("STALE_AGENT_OUTPUT"));
}

#[test]
fn source_review_rejects_a_tool_reply_and_non_loopback_endpoint() {
    let reply = json!({"choices": [{"message":{"tool_calls":[{"function":{"name":"view_file"}}]}}]});
    let (url, script) = serve(vec![reply.to_string()]);
    let mut req = request(&url, SOURCE_REVIEW_MODE, "Review [[app.rs]]");
    req.provider = "kortex".into();
    let hook: Hook = Box::new(|engine| {
        std::fs::write(engine.ai_tools.get_root_path().join("app.rs"), "fn main() {}").unwrap();
        None
    });
    assert!(run_with(req, Some(hook)).res.unwrap_err().to_string().contains("returned a tool call"));
    assert_eq!(script.lock().unwrap().1.len(), 1);
    let mut req = request("http://192.0.2.1:8001", SOURCE_REVIEW_MODE, "Review [[app.rs]]");
    req.provider = "kortex".into();
    assert!(run(req).unwrap_err().to_string().contains("numeric loopback address"));
}

#[test]
fn source_review_refuses_an_http_redirect() {
    let (url, script) = serve_with_status(vec![String::new()], StatusCode::TEMPORARY_REDIRECT);
    let mut req = request(&url, SOURCE_REVIEW_MODE, "Review [[app.rs]]");
    req.provider = "kortex".into();
    let hook: Hook = Box::new(|engine| {
        std::fs::write(engine.ai_tools.get_root_path().join("app.rs"), "fn main() {}").unwrap();
        None
    });
    assert!(run_with(req, Some(hook)).res.unwrap_err().to_string().contains("HTTP 307"));
    assert_eq!(script.lock().unwrap().1.len(), 1);
}

#[test]
fn repeated_unchanged_writes_stop_without_duplicate_file_events() {
    let write = sse_tool("write_to_file", json!({"path": "notes.txt", "content": "One note"}));
    let (url, script) = serve(vec![write]);
    let out = run_with(request(&url, "Agent", "Save a note."), Some(deny_hook()));
    assert!(out.res.unwrap().contains("left the file unchanged"));
    assert_eq!(script.lock().unwrap().1.len(), 3);
    assert_eq!(out.events.iter().filter(|(event, _)| event == "file-changed").count(), 1);
    assert!(!out.events.iter().any(|(event, _)| event == "ai-run-summary"));
}

#[test]
fn incompatible_grammar_and_tools_are_reported_without_retries() {
    let reply = json!({"error": {"message": "Cannot use custom grammar constraints with tools."}});
    let (url, script) = serve_with_status(vec![reply.to_string()], StatusCode::BAD_REQUEST);
    let error = run(request(&url, "Agent", "Reply with hello")).unwrap_err();
    assert!(error.to_string().contains("cannot combine custom grammar constraints with tools"));
    assert_eq!(script.lock().unwrap().1.len(), 1);
}

#[test]
fn finish_only_stream_fails_without_entering_another_iteration() {
    let finish = json!({"choices":[{"index":0,"delta":{},"finish_reason":"stop"}]});
    let (url, script) = serve(vec![format!("data: {finish}\n\ndata: [DONE]\n\n")]);
    let error = run(request(&url, "Agent", "Reply with hello")).unwrap_err();
    assert!(error.to_string().contains("returned no reply"));
    assert_eq!(script.lock().unwrap().1.len(), 1);
}

#[test]
fn plain_answer_is_returned_after_one_model_call() {
    let (url, script) = serve(vec![sse_text("The answer is four.")]);
    let out = run(request(&url, "Agent", "What is two plus two? Answer briefly.")).unwrap();
    assert!(out.contains("The answer is four."), "{out}");
    assert_eq!(script.lock().unwrap().1.len(), 1);
}

#[test]
fn tool_call_result_is_fed_back_then_final_answer() {
    let (url, script) = serve(vec![
        sse_tool("view_file", json!({"path": "hello.txt"})),
        sse_text("The file says marker-contents-42. MISSION_ACCOMPLISHED"),
    ]);
    let out = run(request(&url, "Agent", "What does hello.txt say?")).unwrap();
    assert!(out.contains("marker-contents-42"), "{out}");
    let g = script.lock().unwrap();
    assert_eq!(g.1.len(), 2, "one tool turn + one answer turn");
    assert!(last_tool_message(&g.1[1]).contains("marker-contents-42"), "{}", g.1[1]);
}

#[test]
fn tool_error_is_reported_to_the_model_and_loop_continues() {
    let (url, script) = serve(vec![
        sse_tool("view_file", json!({"path": "does/not/exist.txt"})),
        sse_text("That file does not exist. MISSION_ACCOMPLISHED"),
    ]);
    let (out, log) = run_logged(request(&url, "Agent", "What does does/not/exist.txt say?"));
    assert!(out.unwrap().contains("does not exist"));
    assert_eq!(script.lock().unwrap().1.len(), 2);
    let result_line = log.lines().find(|l| l.contains("ai-tool-result")).unwrap_or_default().to_lowercase();
    assert!(result_line.contains("error") || result_line.contains("not found") || result_line.contains("no such"), "{log}");
}

#[test]
fn iteration_budget_stops_a_model_that_never_stops_calling_tools() {
    std::env::set_var("KORTEX_SUBAGENT_MAX_ITERS", "3");
    let (url, script) = serve(vec![sse_tool("view_file", json!({"path": "hello.txt"}))]);
    let _ = run(request(&url, "Subagent", "Read hello.txt over and over."));
    let n = script.lock().unwrap().1.len();
    assert!(n <= 3, "model called {n} times with a budget of 3");
    assert!(n >= 1);
}
