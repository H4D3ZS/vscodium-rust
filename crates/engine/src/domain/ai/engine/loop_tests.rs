//! Characterization tests: drive `Sentient::autonomous_loop` against a scripted
//! OpenAI-compatible SSE server (provider `vllm`, keyless, non-local).
use super::types::*;
use crate::services::AppServices;
use axum::{extract::State, response::IntoResponse, routing::post, Json, Router};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

type Script = Arc<Mutex<(Vec<String>, Vec<Value>)>>;

/// One scripted SSE reply: text content.
fn sse_text(text: &str) -> String {
    let chunk = json!({"choices":[{"index":0,"delta":{"content":text}}]});
    format!("data: {chunk}\n\ndata: [DONE]\n\n")
}

/// One scripted SSE reply: a single native tool call.
fn sse_tool(name: &str, args: Value) -> String {
    let tc = json!({"index":0,"id":"call_1","type":"function",
        "function":{"name":name,"arguments":args.to_string()}});
    let chunk = json!({"choices":[{"index":0,"delta":{"tool_calls":[tc]}}]});
    let fin = json!({"choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}]});
    format!("data: {chunk}\n\ndata: {fin}\n\ndata: [DONE]\n\n")
}

async fn handle(State(s): State<Script>, Json(body): Json<Value>) -> axum::response::Response {
    let mut g = s.lock().unwrap();
    // The loop first asks the same endpoint (non-streaming) to classify the
    // user's intent (always CHAT here); answer that out of band so it neither
    // consumes a scripted reply nor counts as a model turn.
    if body["stream"] != json!(true) {
        let text = "CHAT";
        return Json(json!({"choices":[{"message":{"role":"assistant","content":text}}]})).into_response();
    }
    g.1.push(body);
    let reply = if g.0.len() > 1 { g.0.remove(0) } else { g.0[0].clone() };
    ([("content-type", "text/event-stream")], reply).into_response()
}

/// Starts the fake server on its own thread; returns its base URL and the script.
fn serve(replies: Vec<String>) -> (String, Script) {
    let script: Script = Arc::new(Mutex::new((replies, Vec::new())));
    let app = Router::new().route("/v1/chat/completions", post(handle)).with_state(script.clone());
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async move {
            let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            tx.send(l.local_addr().unwrap().port()).unwrap();
            axum::serve(l, app).await.unwrap();
        });
    });
    (format!("http://127.0.0.1:{}", rx.recv().unwrap()), script)
}

fn request(url: &str, mode: &str, prompt: &str) -> AiRequest {
    AiRequest {
        provider: "vllm".into(),
        model: "fake-model".into(),
        messages: vec![ChatMessage {
            role: "user".into(),
            content: Some(MessageContent::Text(prompt.into())),
            tool_calls: None,
            tool_call_id: None,
            metadata: None,
        }],
        temperature: Some(0.0),
        autonomous: true,
        mode: Some(mode.into()),
        cyber_mode: None,
        root_access: None,
        inference_url: Some(url.into()),
        tools: None,
        reasoning_budget: None,
        reasoning_effort: None,
        reasoning_enabled: None,
        feature: None,
    }
}

/// Runs one loop; returns the result and the engine's mirrored activity log.
fn run_logged(req: AiRequest) -> (anyhow::Result<String>, String) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("hello.txt"), "marker-contents-42\n").unwrap();
    // `new_headless` roots the engine at the cwd; point it at the tempdir for
    // construction only so no `.aim` state leaks into (or out of) the repo.
    let svc = {
        static CWD: Mutex<()> = Mutex::new(());
        let _g = CWD.lock().unwrap_or_else(|e| e.into_inner());
        let old = std::env::current_dir().unwrap();
        std::env::set_current_dir(dir.path()).unwrap();
        let svc = AppServices::init(dir.path().join("cfg"));
        std::env::set_current_dir(old).unwrap();
        svc
    };
    let engine = svc.ai.engine.clone();
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let res = rt.block_on(engine.clone().autonomous_loop(req, None));
    let log = engine.activity_log.lock().unwrap().join("\n");
    (res, log)
}

fn run(req: AiRequest) -> anyhow::Result<String> {
    run_logged(req).0
}

fn last_tool_message(body: &Value) -> String {
    let msgs = body["messages"].as_array().cloned().unwrap_or_default();
    msgs.iter()
        .rev()
        .find(|m| m["role"] == "tool")
        .map(|m| m["content"].to_string())
        .unwrap_or_default()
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
