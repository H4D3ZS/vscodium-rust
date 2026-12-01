use super::*;

// Synthetic — shaped from the public Anthropic Messages API docs, not a
// live Claude Code capture. Replace with a real capture when one exists
// (plan §2.3 "Done when").
fn cc_request() -> Value {
    json!({
        "model": "claude-sonnet-4-5",
        "max_tokens": 1024,
        "temperature": 0,
        "system": [
            { "type": "text", "text": "You are a coding agent." },
            { "type": "text", "text": "Be terse.", "cache_control": { "type": "ephemeral" } }
        ],
        "tools": [
            { "name": "read_file",
              "description": "Read a file",
              "input_schema": { "type": "object", "properties": { "path": { "type": "string" } }, "required": ["path"] } }
        ],
        "tool_choice": { "type": "auto" },
        "stop_sequences": ["\n\nHuman:"],
        "stream": true,
        "messages": [
            { "role": "user", "content": "read config.toml" },
            { "role": "assistant", "content": [
                { "type": "text", "text": "on it" },
                { "type": "tool_use", "id": "toolu_01", "name": "read_file", "input": { "path": "config.toml" } }
            ]},
            { "role": "user", "content": [
                { "type": "tool_result", "tool_use_id": "toolu_01", "content": "port = 8080" }
            ]}
        ]
    })
}

#[test]
fn request_system_blocks_become_a_system_message() {
    let o = anthropic_to_openai(&cc_request()).unwrap();
    let msgs = o["messages"].as_array().unwrap();
    assert_eq!(msgs[0]["role"], "system");
    assert_eq!(msgs[0]["content"], "You are a coding agent.\nBe terse.");
}

#[test]
fn request_tool_use_and_result_round_trip_to_openai_shape() {
    let o = anthropic_to_openai(&cc_request()).unwrap();
    let msgs = o["messages"].as_array().unwrap();
    // system, user, assistant(tool_calls), tool
    assert_eq!(msgs.len(), 4);
    assert_eq!(msgs[1]["role"], "user");
    assert_eq!(msgs[1]["content"], "read config.toml");

    let asst = &msgs[2];
    assert_eq!(asst["role"], "assistant");
    assert_eq!(asst["content"], "on it");
    let call = &asst["tool_calls"][0];
    assert_eq!(call["id"], "toolu_01");
    assert_eq!(call["type"], "function");
    assert_eq!(call["function"]["name"], "read_file");
    assert_eq!(call["function"]["arguments"], "{\"path\":\"config.toml\"}");

    let tool = &msgs[3];
    assert_eq!(tool["role"], "tool");
    assert_eq!(tool["tool_call_id"], "toolu_01");
    assert_eq!(tool["content"], "port = 8080");
}

#[test]
fn request_tools_and_params_translate() {
    let o = anthropic_to_openai(&cc_request()).unwrap();
    assert_eq!(o["model"], "claude-sonnet-4-5");
    assert_eq!(o["max_tokens"], 1024);
    assert_eq!(o["temperature"], 0);
    assert_eq!(o["stream"], true);
    assert_eq!(o["stop"][0], "\n\nHuman:");
    assert_eq!(o["tool_choice"], "auto");
    let t = &o["tools"][0];
    assert_eq!(t["type"], "function");
    assert_eq!(t["function"]["name"], "read_file");
    assert_eq!(t["function"]["parameters"]["required"][0], "path");
}

#[test]
fn tool_choice_any_becomes_required() {
    let mut r = cc_request();
    r["tool_choice"] = json!({ "type": "any" });
    let o = anthropic_to_openai(&r).unwrap();
    assert_eq!(o["tool_choice"], "required");

    r["tool_choice"] = json!({ "type": "tool", "name": "read_file" });
    let o = anthropic_to_openai(&r).unwrap();
    assert_eq!(o["tool_choice"]["function"]["name"], "read_file");
}

#[test]
fn response_text_and_tool_calls_become_content_blocks() {
    let openai = json!({
        "id": "chatcmpl-9",
        "model": "escha",
        "choices": [{
            "index": 0,
            "finish_reason": "tool_calls",
            "message": {
                "role": "assistant",
                "content": "let me check",
                "tool_calls": [{
                    "id": "call_1", "type": "function",
                    "function": { "name": "read_file", "arguments": "{\"path\":\"a.txt\"}" }
                }]
            }
        }],
        "usage": { "prompt_tokens": 12, "completion_tokens": 7 }
    });
    let a = openai_response_to_anthropic(&openai);
    assert_eq!(a["type"], "message");
    assert_eq!(a["role"], "assistant");
    assert_eq!(a["stop_reason"], "tool_use");
    assert_eq!(a["content"][0]["type"], "text");
    assert_eq!(a["content"][0]["text"], "let me check");
    assert_eq!(a["content"][1]["type"], "tool_use");
    assert_eq!(a["content"][1]["name"], "read_file");
    assert_eq!(a["content"][1]["input"]["path"], "a.txt");
    assert_eq!(a["usage"]["input_tokens"], 12);
    assert_eq!(a["usage"]["output_tokens"], 7);
}

#[test]
fn finish_reason_maps() {
    let mk = |fr: &str| {
        json!({ "choices": [{ "finish_reason": fr, "message": { "content": "x" } }] })
    };
    assert_eq!(openai_response_to_anthropic(&mk("stop"))["stop_reason"], "end_turn");
    assert_eq!(openai_response_to_anthropic(&mk("length"))["stop_reason"], "max_tokens");
    assert_eq!(openai_response_to_anthropic(&mk("tool_calls"))["stop_reason"], "tool_use");
}

#[test]
fn sse_render_is_well_formed_and_ordered() {
    let msg = openai_response_to_anthropic(&json!({
        "id": "chatcmpl-x", "model": "escha",
        "choices": [{ "finish_reason": "stop", "message": { "content": "hello world" } }],
        "usage": { "prompt_tokens": 3, "completion_tokens": 2 }
    }));
    let sse = anthropic_message_to_sse(&msg);
    let events: Vec<&str> = sse
        .lines()
        .filter_map(|l| l.strip_prefix("event: "))
        .collect();
    assert_eq!(
        events,
        vec![
            "message_start",
            "content_block_start",
            "content_block_delta",
            "content_block_stop",
            "message_delta",
            "message_stop",
        ]
    );
    // every data line parses as JSON
    for d in sse.lines().filter_map(|l| l.strip_prefix("data: ")) {
        serde_json::from_str::<Value>(d).unwrap();
    }
    assert!(sse.contains("\"text_delta\""));
    assert!(sse.contains("hello world"));
}

#[test]
fn sse_tool_use_block_uses_input_json_delta() {
    let msg = openai_response_to_anthropic(&json!({
        "choices": [{
            "finish_reason": "tool_calls",
            "message": { "content": null, "tool_calls": [{
                "id": "call_9", "type": "function",
                "function": { "name": "grep", "arguments": "{\"q\":\"fn main\"}" }
            }]}
        }]
    }));
    let sse = anthropic_message_to_sse(&msg);
    assert!(sse.contains("\"input_json_delta\""));
    assert!(sse.contains("partial_json"));
    assert!(sse.contains("fn main"));
}

#[test]
fn plain_string_messages_still_work() {
    let r = json!({
        "model": "m", "max_tokens": 10,
        "messages": [{ "role": "user", "content": "hi" }]
    });
    let o = anthropic_to_openai(&r).unwrap();
    assert_eq!(o["messages"][0]["role"], "user");
    assert_eq!(o["messages"][0]["content"], "hi");
    assert!(o.get("tools").is_none());
}
