//! Manual end-to-end check against the real network and the real machine.
//!
//! `cargo test --no-default-features --lib local_runtime::smoke -- --ignored --nocapture`
//! downloads llama.cpp plus the smallest catalog model into the real data
//! dir, starts the server, and holds it for `SMOKE_HOLD_SECS` (default 0) so
//! an external `curl` can hit it.

use super::catalog::Catalog;
use super::{hardware, manager};
use std::sync::atomic::AtomicBool;

#[tokio::test]
#[ignore = "downloads ~1 GB and starts a real server"]
async fn end_to_end_with_smallest_model() {
    let hw = hardware::detect();
    println!("hardware: {hw:#?}");
    let catalog = Catalog::load();
    println!("recommended: {:?}", catalog.recommend(&hw).map(|m| &m.id));
    let smallest = catalog.chat().min_by_key(|m| m.size_bytes).expect("catalog has chat models");
    println!("smoke model: {} ({} MB)", smallest.id, smallest.size_mb());

    let cancel = AtomicBool::new(false);
    let last = std::sync::Mutex::new((String::new(), 0u64));
    let on_stage = |stage: &str, p: super::download::Progress| {
        let mut l = last.lock().unwrap();
        let pct = if p.total > 0 { p.downloaded * 100 / p.total } else { 0 };
        if l.0 != stage || pct >= l.1 + 20 || p.phase == super::download::Phase::Verifying && l.1 != 101 {
            println!("  [{stage}] {:?} {pct}% ({} MB)", p.phase, p.downloaded / 1_048_576);
            *l = (stage.to_string(), if p.phase == super::download::Phase::Verifying { 101 } else { pct });
        }
    };
    manager::provision(&catalog, smallest, &hw, &on_stage, &cancel).await.expect("provision");
    let ai = manager::start(&catalog, smallest, &hw).await.expect("start");
    println!("chat base url: {}", ai.chat.base_url());
    println!("embed base url: {:?}", ai.embed.map(|e| e.base_url()));
    let reply = manager::test_chat(&ai, "Reply with the single word: pong").await.expect("chat");
    println!("chat reply: {reply:?}");
    let hold: u64 = std::env::var("SMOKE_HOLD_SECS").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    tokio::time::sleep(std::time::Duration::from_secs(hold)).await;
    manager::stop();
}
