//! Tests for request compression.
use super::*;
use serde_json::json;

fn tool(name: &str) -> Value {
    json!({
        "type": "function",
        "function": {
            "name": name,
            "description": format!("Does the {name} thing in great detail with many caveats and notes."),
            "parameters": {
                "type": "object",
                "properties": { "x": {"type": "string"}, "y": {"type": "integer"} },
                "required": ["x"]
            }
        }
    })
}

fn req_with(n: usize) -> Value {
    let tools: Vec<Value> = (0..n).map(|i| tool(&format!("tool_{i}"))).collect();
    json!({
        "model": "local",
        "messages": [{"role": "system", "content": "You are an agent."},
                     {"role": "user", "content": "go"}],
        "tools": tools
    })
}

#[test]
fn disabled_is_noop() {
    let mut b = req_with(20);
    let before = b.clone();
    let r = compress_openai_request(&mut b, &HarnessConfig::default());
    assert!(!r.applied);
    assert_eq!(b, before);
}

#[test]
fn compacts_non_core_tools() {
    let _g = stash::test_lock();
    stash::clear();
    let mut b = req_with(20);
    let cfg = HarnessConfig { enabled: true, ..Default::default() };
    let r = compress_openai_request(&mut b, &cfg);
    assert!(r.applied);
    assert_eq!(r.tools_in, 20);
    // 3 extra kept inline + the synthetic `expand`
    assert_eq!(r.tools_inline_out, 4);
    assert_eq!(r.tools_compacted, 17);
    assert!(r.saved() > 0);
    // system message now carries the contract + signatures
    let sys = b["messages"][0]["content"].as_str().unwrap();
    assert!(sys.contains("<tool_call>"));
    assert!(sys.contains("tool_19("));
    assert!(sys.contains("You are an agent."));
}

#[test]
fn keeps_core_tools_inline() {
    let mut b = json!({
        "messages": [{"role":"user","content":"go"}],
        "tools": [tool("read_file"), tool("edit_file"), tool("bash"),
                  tool("weird_a"), tool("weird_b"), tool("weird_c"),
                  tool("weird_d"), tool("weird_e")]
    });
    let cfg = HarnessConfig { enabled: true, keep_extra_inline: 0, ..Default::default() };
    let r = compress_openai_request(&mut b, &cfg);
    let names: Vec<&str> = b["tools"].as_array().unwrap().iter()
        .filter_map(|t| t["function"]["name"].as_str()).collect();
    assert!(names.contains(&"read_file"));
    assert!(names.contains(&"bash"));
    assert!(names.contains(&"expand"));
    assert!(!names.contains(&"weird_a"));
    assert_eq!(r.tools_compacted, 5);
}

#[test]
fn idempotent() {
    let mut b = req_with(20);
    let cfg = HarnessConfig { enabled: true, ..Default::default() };
    compress_openai_request(&mut b, &cfg);
    let once = b.clone();
    compress_openai_request(&mut b, &cfg);
    assert_eq!(b, once);
}

#[test]
fn rehydrate_finds_stashed_schema() {
    let _g = stash::test_lock();
    stash::clear();
    let mut b = req_with(20);
    let cfg = HarnessConfig { enabled: true, ..Default::default() };
    compress_openai_request(&mut b, &cfg);
    let s = rehydrate(&b, "tool_15").expect("stashed");
    assert_eq!(s["function"]["name"], "tool_15");
}

#[test]
fn expand_roundtrip_and_sticky() {
    let _g = stash::test_lock();
    stash::clear();
    let cfg = HarnessConfig { enabled: true, ..Default::default() };

    // Turn 1: compact — tool_15 goes to the signature block + the stash.
    let mut b1 = req_with(20);
    let r1 = compress_openai_request(&mut b1, &cfg);
    assert!(r1.tools_compacted > 0);
    assert!(!b1["messages"][0]["content"].as_str().unwrap().contains(r#""name": "tool_15""#));

    // The agent's `expand` handler resolves it from the model-keyed stash.
    let schema = expand_tool("local", "tool_15").expect("expandable");
    assert_eq!(schema["function"]["name"], "tool_15");
    assert!(expand_tool("local", "never_seen").is_none());

    // Turn 2: same model — tool_15 is now sticky, stays inline (full schema).
    let mut b2 = req_with(20);
    compress_openai_request(&mut b2, &cfg);
    let names: Vec<&str> = b2["tools"].as_array().unwrap().iter()
        .filter_map(|t| t["function"]["name"].as_str()).collect();
    assert!(names.contains(&"tool_15"), "expanded tool should be inline on the next turn");
}

#[test]
fn small_tool_arrays_untouched() {
    // Isolate the schema-compaction axis: tool_output/steer now default on
    // independently (see `ToolOutputConfig`/`SteerConfig::from_env`), so
    // pin them off here to test what this case actually means — a small
    // tool array isn't compacted.
    let _g = stash::test_lock();
    std::env::set_var("KORTEX_HARNESS_TOOL_OUTPUT", "0");
    std::env::set_var("KORTEX_HARNESS_STEER", "0");
    let mut b = req_with(3);
    let cfg = HarnessConfig { enabled: true, ..Default::default() };
    let r = compress_openai_request(&mut b, &cfg);
    std::env::remove_var("KORTEX_HARNESS_TOOL_OUTPUT");
    std::env::remove_var("KORTEX_HARNESS_STEER");
    assert_eq!(r.tools_compacted, 0);
    assert_eq!(r.tools_inline_out, 0);
    assert!(!r.applied);
}
