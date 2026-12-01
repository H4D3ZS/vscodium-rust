//! The Lemonade flow against a fake `lemond` HTTP server.

use super::*;
use crate::domain::ai::local_runtime::catalog::Catalog;
use crate::domain::ai::local_runtime::hardware::{GpuInfo, GpuVendor, NpuInfo};
use crate::domain::ai::local_runtime::recipe::plan_for;
use axum::{extract::State, response::IntoResponse, routing::{get, post}, Json, Router};
use serde_json::json;
use std::sync::Arc;

type Calls = Arc<Mutex<Vec<(String, Value)>>>;

fn system_info() -> Value {
    json!({"recipes": {
        "llamacpp": {"default_backend": "vulkan", "backends": {
            "rocm": {"state": "unsupported"},
            "vulkan": {"state": "installable"},
            "cpu": {"state": "installed"}}},
        "ryzenai-llm": {"backends": {"npu": {"state": "installable"}}}
    }})
}

async fn record(State(c): State<Calls>, path: &str, body: Value) {
    c.lock().unwrap().push((path.to_string(), body));
}

async fn start_fake() -> (Calls, u16) {
    let calls: Calls = Arc::default();
    let app = Router::new()
        .route("/v1/health", get(|| async { Json(json!({"status": "ok"})) }))
        .route("/v1/system-info", get(|| async { Json(system_info()) }))
        .route("/v1/install", post(|s: State<Calls>, Json(b): Json<Value>| async move {
            record(s, "install", b).await;
            Json(json!({"status": "success"}))
        }))
        .route("/v1/load", post(|s: State<Calls>, Json(b): Json<Value>| async move {
            record(s, "load", b).await;
            Json(json!({"status": "success"}))
        }))
        .route("/v1/pull", post(|s: State<Calls>, Json(b): Json<Value>| async move {
            record(s, "pull", b).await;
            let sse = "event: progress\ndata: {\"bytes_downloaded\":50,\"bytes_total\":100,\"total_download_size\":100}\n\n\
                       event: progress\ndata: {\"bytes_downloaded\":100,\"bytes_total\":100,\"total_download_size\":100}\n\n\
                       event: complete\ndata: {\"status\":\"success\"}\n\n";
            ([("content-type", "text/event-stream")], sse).into_response()
        }))
        .with_state(calls.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (calls, port)
}

fn amd_windows(npu: bool) -> HardwareProfile {
    HardwareProfile {
        os: "windows".into(),
        arch: "x86_64".into(),
        cpu_cores: 16,
        total_ram_mb: 32 * 1024,
        free_ram_mb: 20 * 1024,
        gpus: vec![GpuInfo { vendor: GpuVendor::Amd, name: "Radeon 890M".into(), vram_mb: 0, unified: true }],
        npu: npu.then(|| NpuInfo { name: "NPU".into(), family: "XDNA2".into() }),
    }
}

#[test]
fn pick_backend_prefers_requested_then_default_then_any() {
    let si = system_info();
    assert_eq!(pick_backend(&si, "llamacpp", Some("vulkan")).as_deref(), Some("vulkan"));
    assert_eq!(pick_backend(&si, "llamacpp", Some("rocm")).as_deref(), Some("vulkan"), "rocm unsupported -> default");
    assert_eq!(pick_backend(&si, "ryzenai-llm", None).as_deref(), Some("npu"));
    assert_eq!(pick_backend(&si, "whisper", None), None);
}

#[tokio::test]
async fn pull_installs_backend_then_downloads_chat_and_embedding_with_progress() {
    let (calls, port) = start_fake().await;
    let c = LemonadeClient::new(&Endpoint { port }.root_url());
    let (hw, catalog) = (amd_windows(false), Catalog::bundled());
    let plan = plan_for(&hw, false);
    let chat = catalog.get("qwen3-4b-instruct-2507").unwrap();
    let job = Job { hw: &hw, catalog: &catalog, plan: &plan, chat };

    let seen = Mutex::new(Vec::new());
    let on_stage = |stage: &str, p: Progress| seen.lock().unwrap().push((stage.to_string(), p.downloaded, p.total));
    pull_all(&c, &job, &on_stage, &AtomicBool::new(false)).await.unwrap();

    let calls = calls.lock().unwrap().clone();
    let kinds: Vec<_> = calls.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(kinds, ["install", "pull", "pull"], "the shared backend is installed once, before the first pull");
    assert_eq!(calls[0].1, json!({"recipe": "llamacpp", "backend": "vulkan", "stream": false}));
    assert_eq!(calls[1].1["model_name"], "Qwen3-4B-Instruct-2507-GGUF");
    assert_eq!(calls[2].1["model_name"], "Qwen3-Embedding-0.6B-GGUF");
    let seen = seen.lock().unwrap();
    assert!(seen.iter().any(|(s, d, t)| s.contains("Qwen3 4B") && (*d, *t) == (100, 100)), "{seen:?}");
}

#[tokio::test]
async fn load_passes_context_and_backend_and_reports_both_models() {
    let (calls, port) = start_fake().await;
    let c = LemonadeClient::new(&Endpoint { port }.root_url());
    let (hw, catalog) = (amd_windows(false), Catalog::bundled());
    let plan = plan_for(&hw, false);
    let chat = catalog.get("qwen3-4b-instruct-2507").unwrap();
    let job = Job { hw: &hw, catalog: &catalog, plan: &plan, chat };

    let ai = load_all(&c, &job, port).await.unwrap();
    assert_eq!(ai.model_id, "Qwen3-4B-Instruct-2507-GGUF");
    assert_eq!(ai.embed_model.as_deref(), Some("Qwen3-Embedding-0.6B-GGUF"));
    assert_eq!(ai.chat.base_url(), format!("http://127.0.0.1:{port}/v1"));

    let loads: Vec<Value> = calls.lock().unwrap().iter().filter(|(k, _)| k == "load").map(|(_, b)| b.clone()).collect();
    assert_eq!(loads[0]["llamacpp_backend"], "vulkan");
    assert!(loads[0]["ctx_size"].as_u64().unwrap() >= 4096);
    assert!(loads[1].get("ctx_size").is_none(), "embedding model keeps Lemonade's own context");
}

#[tokio::test]
async fn ryzen_ai_npu_model_uses_the_ryzenai_recipe_backend() {
    let (calls, port) = start_fake().await;
    let c = LemonadeClient::new(&Endpoint { port }.root_url());
    let (hw, catalog) = (amd_windows(true), Catalog::bundled());
    let plan = plan_for(&hw, false);
    let chat = catalog.get("qwen2.5-coder-7b-npu").unwrap();
    let job = Job { hw: &hw, catalog: &catalog, plan: &plan, chat };
    pull_all(&c, &job, &|_, _| {}, &AtomicBool::new(false)).await.unwrap();
    let first = calls.lock().unwrap()[0].clone();
    assert_eq!(first, ("install".to_string(), json!({"recipe": "ryzenai-llm", "backend": "npu", "stream": false})));
}

#[tokio::test]
async fn cancelling_a_pull_stops_it() {
    let (_calls, port) = start_fake().await;
    let c = LemonadeClient::new(&Endpoint { port }.root_url());
    let err = c.pull("Qwen3-0.6B-GGUF", &|_| {}, &AtomicBool::new(true)).await.unwrap_err();
    assert!(err.contains("cancelled"));
}
