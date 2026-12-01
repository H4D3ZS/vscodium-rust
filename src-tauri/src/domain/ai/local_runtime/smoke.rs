//! Manual end-to-end check against the real network and the real machine.
//!
//! ```text
//! VSCODIUM_AI_DIR=/Volumes/WD-SSD/vscodium-models SMOKE_BACKEND=lemonade \
//!   cargo test --no-default-features --lib local_runtime::smoke -- --ignored --nocapture
//! ```
//! Downloads the runtime (consent is implied by running this test) and the
//! smallest catalog model the backend serves into `VSCODIUM_AI_DIR`, starts it,
//! asks for one chat completion and one embedding, and holds the server for
//! `SMOKE_HOLD_SECS` so an external `curl` can hit it.

use super::backend::Job;
use super::catalog::{Catalog, ModelKind};
use super::{hardware, manager};
use std::sync::atomic::AtomicBool;

#[tokio::test]
#[ignore = "downloads a runtime and a model and starts a real server"]
async fn end_to_end_with_smallest_model() {
    let hw = hardware::detect();
    println!("hardware: {hw:#?}");
    let plan = manager::runtime_plan(&hw);
    println!("plan: {:?} ({})", plan.recipes, plan.reason);
    let want = std::env::var("SMOKE_BACKEND").ok();
    let backend = manager::select_backend(&hw, want.as_deref());
    println!("backend: {}", backend.label());

    let catalog = Catalog::load();
    let rec = manager::propose(backend.as_ref(), &hw, &catalog, &plan, None);
    println!("recommended: {:?}", rec.model.as_ref().map(|m| &m.id));
    let smallest = catalog
        .models
        .iter()
        .filter(|m| m.kind == ModelKind::Chat && backend.can_serve(m) && plan.allows(&m.recipe))
        .min_by_key(|m| m.size_mb)
        .expect("backend serves at least one model");
    println!("smoke model: {} ({} MB)", smallest.id, smallest.size_mb);
    println!("runtime download: {:?}", backend.runtime_download(&hw).await);

    let last = std::sync::Mutex::new((String::new(), 0u64));
    let on_stage = |stage: &str, p: super::download::Progress| {
        let mut l = last.lock().unwrap();
        let pct = if p.total > 0 { p.downloaded * 100 / p.total } else { 0 };
        if l.0 != stage || pct >= l.1 + 25 {
            println!("  [{stage}] {pct}% ({} MB)", p.downloaded / 1_048_576);
            *l = (stage.to_string(), pct);
        }
    };
    let job = Job { hw: &hw, catalog: &catalog, plan: &plan, chat: smallest };
    manager::provision(backend.as_ref(), &job, &on_stage, &AtomicBool::new(false)).await.expect("provision");
    let ai = manager::start(backend.as_ref(), &job).await.expect("start");
    println!("chat base url: {}  model: {}", ai.chat.base_url(), ai.model_id);
    println!("embed: {:?} {:?}", ai.embed.map(|e| e.base_url()), ai.embed_model);
    let reply = manager::test_chat(&ai, "Reply with the single word: pong").await.expect("chat");
    println!("chat reply: {reply:?}");
    let hold: u64 = std::env::var("SMOKE_HOLD_SECS").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    tokio::time::sleep(std::time::Duration::from_secs(hold)).await;
    manager::stop();
}
