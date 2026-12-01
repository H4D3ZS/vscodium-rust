//! With no catalog loaded the retrieval proxy must forward every request
//! unchanged to the upstream that matches its dialect.

use std::sync::{Arc, Mutex};

use axum::{body::Bytes, extract::State, http::Uri, routing::any, Router};
use kortex_proxy::retrieval::context::RetrievalEngine;
use kortex_proxy::retrieval::server::{build_router, AppState};

type Seen = Arc<Mutex<Vec<(String, Vec<u8>)>>>;

async fn serve(app: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}")
}

/// Upstream that records `(path, body)` and answers `ok`.
async fn recording_upstream() -> (String, Seen) {
    let seen: Seen = Arc::default();
    async fn handler(State(seen): State<Seen>, uri: Uri, body: Bytes) -> &'static str {
        seen.lock().unwrap().push((uri.path().to_string(), body.to_vec()));
        "ok"
    }
    let app = Router::new().route("/*p", any(handler)).with_state(seen.clone());
    (serve(app).await, seen)
}

async fn proxy_for(openai: &str, anthropic: &str, ollama: &str) -> String {
    std::env::set_var("KORTEX_AIM_CATALOG", "/nonexistent/kortex-aim-catalog");
    let state = AppState {
        http_client: reqwest::Client::new(),
        ollama_url: ollama.to_string(),
        openai_url: openai.to_string(),
        anthropic_url: anthropic.to_string(),
        retrieval: Arc::new(RetrievalEngine::load()),
    };
    assert!(!state.retrieval.is_active());
    serve(build_router(state)).await
}

#[tokio::test]
async fn requests_reach_the_upstream_for_their_dialect_unchanged() {
    let (openai, openai_seen) = recording_upstream().await;
    let (anthropic, anthropic_seen) = recording_upstream().await;
    let (ollama, ollama_seen) = recording_upstream().await;
    let proxy = proxy_for(&openai, &anthropic, &ollama).await;
    let client = reqwest::Client::new();

    let chat = br#"{"model":"m","messages":[{"role":"user","content":"explain the scheduler loop in detail"}]}"#;
    for (path, seen) in [
        ("/v1/chat/completions", &openai_seen),
        ("/v1/messages", &anthropic_seen),
        ("/api/chat", &ollama_seen),
    ] {
        let resp = client.post(format!("{proxy}{path}")).body(chat.to_vec()).send().await.unwrap();
        assert_eq!(resp.text().await.unwrap(), "ok");
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1, "{path}");
        assert_eq!(seen[0].0, path);
        let got: serde_json::Value = serde_json::from_slice(&seen[0].1).unwrap();
        let want: serde_json::Value = serde_json::from_slice(chat).unwrap();
        assert_eq!(got, want, "{path} body must not be rewritten without a catalog");
    }
}

#[tokio::test]
async fn non_json_bodies_are_forwarded_verbatim_and_unknown_paths_go_to_ollama() {
    let (openai, openai_seen) = recording_upstream().await;
    let (ollama, ollama_seen) = recording_upstream().await;
    let proxy = proxy_for(&openai, &openai, &ollama).await;
    let client = reqwest::Client::new();

    client.post(format!("{proxy}/v1/chat/completions")).body("not json").send().await.unwrap();
    assert_eq!(openai_seen.lock().unwrap()[0].1, b"not json");

    client.get(format!("{proxy}/api/tags")).send().await.unwrap();
    assert_eq!(ollama_seen.lock().unwrap()[0].0, "/api/tags");
}
