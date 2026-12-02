use super::*;

#[test]
fn kortex_coding_modes_preserve_native_tools_after_harness_compression() {
    for mode in ["Agent", "Plan", "Fast", "Verify", "Autonomous"] {
        let tools = (0..6)
            .map(|index| {
                json!({
                    "name": format!("read_fixture_{index}"),
                    "description": "Read a local test fixture",
                    "parameters": {"type": "object", "properties": {}}
                })
            })
            .collect();
        let mut st = LoopState {
            active_provider: "kortex".into(),
            mode_str: mode.into(),
            is_native_api: true,
            tools,
            payload: json!({
                "model": "kortex-coding-payload-fixture",
                "messages": [{"role": "user", "content": "Read the fixture"}]
            }),
            ..LoopState::default()
        };
        let harness = kortex_harness::HarnessConfig {
            enabled: true,
            constrain_grammar: true,
            ..Default::default()
        };

        Sentient::inject_openai_tools(&mut st, harness);

        assert!(st.payload.get("grammar").is_none(), "{mode}");
        assert!(
            st.payload["_kortex_harness"]["compacted_schemas"].is_object(),
            "{mode}"
        );
        let tools = st.payload["tools"].as_array().unwrap();
        assert!(
            tools
                .iter()
                .any(|tool| tool["function"]["name"] == "read_fixture_0"),
            "{mode}"
        );
        assert_eq!(st.payload["tool_choice"], "auto", "{mode}");
    }
}

#[test]
fn security_mode_drops_grammar_so_kortex_accepts_native_tools() {
    // Kortex rejects a custom grammar sent alongside the tools field. The
    // Security / offensive bug-bounty workflow must still send native tools,
    // so the grammar has to be dropped for non-coding modes too — previously
    // only Agent/Plan/Fast/Verify/Autonomous dropped it and Security 400'd.
    let tools = (0..4)
        .map(|index| {
            json!({
                "name": format!("recon_{index}"),
                "description": "A recon tool",
                "parameters": {"type": "object", "properties": {}}
            })
        })
        .collect();
    let mut st = LoopState {
        active_provider: "kortex".into(),
        mode_str: "Security".into(),
        is_native_api: true,
        tools,
        payload: json!({
            "model": "kortex-security-fixture",
            "messages": [{"role": "user", "content": "Audit the in-scope target"}]
        }),
        ..LoopState::default()
    };
    let harness = kortex_harness::HarnessConfig {
        enabled: true,
        constrain_grammar: true,
        ..Default::default()
    };

    Sentient::inject_openai_tools(&mut st, harness);

    assert!(
        st.payload.get("grammar").is_none(),
        "Security mode must not send a custom grammar with native tools"
    );
    let tools = st.payload["tools"].as_array().unwrap();
    assert!(tools
        .iter()
        .any(|tool| tool["function"]["name"] == "recon_0"));
}
