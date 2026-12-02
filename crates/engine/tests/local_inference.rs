//! Opt-in checks against a running, OpenAI-compatible local model.
//! Set VSCODIUM_TEST_MODEL_URL to its numeric loopback origin and
//! VSCODIUM_TEST_MODEL to the loaded model ID, then run this test with --ignored.

use engine::ai_engine::types::{AiRequest, ChatMessage, MessageContent, SOURCE_REVIEW_MODE};
use engine::services::AppServices;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use url::{Host, Url};

fn model_config() -> (String, String) {
    let base = std::env::var("VSCODIUM_TEST_MODEL_URL").expect("set VSCODIUM_TEST_MODEL_URL");
    let url = Url::parse(&base).expect("valid model server URL");
    assert!(matches!(url.scheme(), "http" | "https"));
    assert!(match url.host() {
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        _ => false,
    });
    assert!(url.username().is_empty() && url.password().is_none());
    assert!(url.query().is_none() && url.fragment().is_none());
    let model = std::env::var("VSCODIUM_TEST_MODEL").expect("set VSCODIUM_TEST_MODEL");
    assert!(!model.trim().is_empty());
    (base, model)
}

fn request(base: &str, model: &str, mode: &str, question: &str) -> AiRequest {
    AiRequest {
        provider: "kortex".into(),
        model: model.into(),
        mode: Some(mode.into()),
        inference_url: Some(base.into()),
        temperature: Some(0.0),
        messages: vec![ChatMessage {
            role: "user".into(),
            content: Some(MessageContent::Text(question.into())),
            ..Default::default()
        }],
        ..Default::default()
    }
}

fn workspace_services(path: &Path) -> AppServices {
    static CWD: Mutex<()> = Mutex::new(());
    let _guard = CWD.lock().unwrap();
    let original = std::env::current_dir().unwrap();
    std::env::set_current_dir(path).unwrap();
    let services = AppServices::init(path.join("config"));
    std::env::set_current_dir(original).unwrap();
    services
}

#[tokio::test]
#[ignore = "requires an OpenAI-compatible local model server"]
async fn ask_and_source_review_with_a_live_model() {
    let (base, model) = model_config();
    let workspace = tempfile::tempdir().unwrap();
    let permissions = workspace.path().join("permissions.rs");
    let source = concat!(
        "pub fn can_view_record(request_user: u64, record_owner: u64, is_admin: bool) -> bool {\n",
        "    is_admin || request_user != record_owner\n",
        "}\n",
    );
    std::fs::write(&permissions, source).unwrap();
    let services = workspace_services(workspace.path());
    let engine = services.ai.engine.clone();

    let segments = Arc::new(Mutex::new(String::new()));
    let capture = segments.clone();
    let on_chunk: Arc<dyn Fn(&str) + Send + Sync> = Arc::new(move |chunk| {
        if !chunk.starts_with("[METRICS:") && !chunk.starts_with("[STREAM_STATS:") {
            capture.lock().unwrap().push_str(chunk);
        }
    });
    let started = Instant::now();
    let ask = request(
        &base,
        &model,
        "Ask",
        "What is 19 + 23? Reply only with the number.",
    );
    let reply = tokio::time::timeout(
        Duration::from_secs(90),
        engine.clone().autonomous_loop(ask, Some(on_chunk)),
    )
    .await
    .expect("Ask timed out")
    .expect("Ask request failed");
    assert_eq!(reply.trim(), "42");
    assert_eq!(segments.lock().unwrap().trim(), "42");
    println!("Ask streamed the expected reply in {:?}", started.elapsed());

    let started = Instant::now();
    let review = request(
        &base,
        &model,
        SOURCE_REVIEW_MODE,
        "Only administrators and a record's owner may view that record. Review [[permissions.rs#L1-L3]] against this rule. Cite the file and line of any violation and give the corrected Rust predicate.",
    );
    let reply = engine
        .autonomous_loop(review, None)
        .await
        .expect("Source Review failed");
    println!(
        "Source Review completed in {:?}\n{reply}",
        started.elapsed()
    );
    assert!(
        reply.contains("permissions.rs#L2"),
        "missing exact source citation"
    );
    let compact: String = reply.chars().filter(|ch| !ch.is_whitespace()).collect();
    assert!(
        compact.contains("request_user==record_owner"),
        "missing corrected predicate"
    );
    assert_eq!(std::fs::read_to_string(permissions).unwrap(), source);
}
