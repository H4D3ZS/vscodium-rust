//! Built-in preset, local-model tool visibility and Docker detection.

use super::preset;
use serde_json::json;

#[test]
fn preset_is_disabled_compact_and_recognised_even_when_renamed() {
    let preset_config = preset::preset();
    assert!(!preset_config.enabled());
    let text = serde_json::to_string(&preset_config).unwrap();
    assert!(text.contains("OPENCYBER_MCP_MODE=compact"));
    assert!(text.contains("OPENCYBER_ENFORCE_SCOPE=1"));
    assert!(preset::is_opencyber_config("renamed", &preset_config));
    assert!(preset::advertises_opencyber(&[
        json!({ "name": "oc_execute" })
    ]));

    let dir = tempfile::tempdir().unwrap();
    let registry = crate::mcp_registry::McpRegistry::new(dir.path().join("mcp_servers.json"));
    let state = futures::executor::block_on(registry.server_state(preset::SERVER_NAME));
    assert_eq!(state, (false, false));
}

#[test]
fn core_tools_survive_local_model_trimming() {
    let mcp = vec![
        json!({ "name": "oc_execute" }),
        json!({ "name": "oc_jwt_decode" }),
    ];
    let mut tools = vec![json!({ "type": "function", "function": { "name": "view_file" } })];
    preset::merge_mcp_tools(&mut tools, &mcp);
    preset::merge_mcp_tools(&mut tools, &mcp);
    assert_eq!(tools.len(), 3);
    tools.truncate(1);
    preset::promote_core_tools(&mut tools, &mcp);
    assert_eq!(tools[0]["function"]["name"], "oc_execute");
    assert_eq!(tools.len(), 2);
}

#[test]
fn docker_states_are_told_apart() {
    use super::docker::{classify, ContainerStatus as S};
    assert_eq!(classify(true, "true\n", ""), S::Running);
    assert_eq!(classify(true, "false\n", ""), S::Stopped);
    let missing = "Error response from daemon: No such container: opencyber-beta";
    assert_eq!(classify(false, "", missing), S::ContainerMissing);
    let no_socket = "dial unix /var/run/docker.sock: connect: no such file or directory";
    assert!(matches!(
        classify(false, "", no_socket),
        S::DaemonUnavailable(_)
    ));
    assert!(S::ContainerMissing
        .remediation()
        .contains("docker pull --platform linux/amd64"));
    assert_eq!(S::Stopped.remediation(), "docker start opencyber-beta");
}
