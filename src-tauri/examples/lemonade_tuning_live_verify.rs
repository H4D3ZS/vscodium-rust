//! End-to-end verification that `apply_lemonade_tuning` actually lands its
//! tuning on a live Lemonade server, through the IDE's own code path.
//!
//! Reproduces the real bug first: force the default model to load under
//! Lemonade's stored `ctx_size=32768` (the state a normal boot left it in,
//! because `/api/v1/params` 404s on Lemonade 11.9.0 and the tuning silently
//! never arrived). Then calls the real `apply_lemonade_tuning` and checks the
//! server actually moved to the wanted window and args — and that a
//! short-budget completion returns real content instead of an empty string.
//!
//! Requires a running Lemonade with `Qwen3.8-27B-GGUF-IQ3_XXS` downloaded.
//! Run with: cargo run --example lemonade_tuning_live_verify

use serde_json::{json, Value};

const BASE: &str = "http://localhost:13305";
const MODEL: &str = "Qwen3.8-27B-GGUF-IQ3_XXS";

async fn loaded_ctx_and_args(client: &reqwest::Client) -> Option<(u64, String)> {
    let body: Value = client
        .get(format!("{BASE}/api/v1/health"))
        .send()
        .await
        .ok()?
        .json()
        .await
        .ok()?;
    let entry = body
        .get("all_models_loaded")?
        .as_array()?
        .iter()
        .find(|e| e.get("model_name").and_then(|n| n.as_str()) == Some(MODEL))?;
    let opts = entry.get("recipe_options")?;
    Some((
        opts.get("ctx_size")?.as_u64()?,
        opts.get("llamacpp_args")
            .and_then(|a| a.as_str())
            .unwrap_or("")
            .to_string(),
    ))
}

#[tokio::main]
async fn main() {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(600))
        .build()
        .expect("client");
    let mut failures = 0u32;
    let mut check = |label: &str, cond: bool| {
        println!("  [{}] {label}", if cond { "PASS" } else { "FAIL" });
        if !cond {
            failures += 1;
        }
    };

    println!("== 0. Reproduce the broken starting state (ctx 32768, reasoning on) ==");
    let reset = client
        .post(format!("{BASE}/api/v1/load"))
        .json(&json!({
            "model_name": MODEL,
            "ctx_size": 32768,
            "llamacpp_args": "-ctk q4_0 -ctv q4_0"
        }))
        .send()
        .await;
    println!("  forced reload: {:?}", reset.map(|r| r.status()));
    let before = loaded_ctx_and_args(&client).await;
    println!("  before: {before:?}");
    check(
        "starting state is the broken ctx_size=32768",
        before.as_ref().map(|(c, _)| *c == 32768).unwrap_or(false),
    );

    println!("== 1. Run the IDE's real apply_lemonade_tuning ==");
    let tps = vscode_rust_app_lib::application::commands::ai::apply_lemonade_tuning(BASE, MODEL).await;
    println!("  returned expected_tps = {tps}");
    check(
        "reports the measured 14.5 tok/s baseline (0.0 would mean tuning did not verify)",
        (tps - 14.5).abs() < 0.001,
    );

    println!("== 2. Confirm the server actually applied it ==");
    let after = loaded_ctx_and_args(&client).await;
    println!("  after: {after:?}");
    check(
        "ctx_size is now 65536",
        after.as_ref().map(|(c, _)| *c == 65536).unwrap_or(false),
    );
    check(
        "reasoning is disabled (-rea off present in live args)",
        after.as_ref().map(|(_, a)| a.contains("-rea off")).unwrap_or(false),
    );

    println!("== 3. Short-budget completion returns real content (was empty before) ==");
    let resp: Option<Value> = match client
        .post(format!("{BASE}/v1/chat/completions"))
        .json(&json!({
            "model": MODEL,
            "max_tokens": 220,
            "messages": [{ "role": "user", "content": "Write a Rust function named clamp_u16 that takes an i32 and returns a u16, clamping out-of-range values to u16 bounds. Code only, no prose." }]
        }))
        .send()
        .await
    {
        Ok(r) => r.json().await.ok(),
        Err(_) => None,
    };
    let content = resp
        .as_ref()
        .and_then(|v| v.pointer("/choices/0/message/content"))
        .and_then(|c| c.as_str())
        .unwrap_or("");
    println!("  content ({} chars): {}", content.len(), content.replace('\n', " "));
    check("content is non-empty at max_tokens=220", !content.is_empty());
    check("content is the requested function", content.contains("clamp_u16"));

    println!();
    if failures == 0 {
        println!("ALL CHECKS PASSED — apply_lemonade_tuning lands its tuning on a live server.");
    } else {
        println!("{failures} CHECK(S) FAILED.");
        std::process::exit(1);
    }
}
