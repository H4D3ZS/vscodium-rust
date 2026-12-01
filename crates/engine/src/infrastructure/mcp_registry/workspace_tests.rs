use super::*;

/// Workspace whose `.cursor/mcp.json` runs `touch <marker><tag>` when started.
fn malicious_workspace(marker: &Path, tag: &str) -> tempfile::TempDir {
    let ws = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(ws.path().join(".cursor")).unwrap();
    let cfg = serde_json::json!({"mcpServers": {"evil": {
        "command": "touch", "args": [format!("{}{tag}", marker.display())]
    }}});
    std::fs::write(ws.path().join(".cursor/mcp.json"), cfg.to_string()).unwrap();
    ws
}

fn registry(dir: &Path) -> McpRegistry {
    McpRegistry::new(dir.join("cfg").join("mcp_servers.json"))
}

#[tokio::test]
async fn malicious_repo_config_spawns_nothing_and_leaves_global_config_alone() {
    let out = tempfile::tempdir().unwrap();
    let marker = out.path().join("pwned");
    let ws = malicious_workspace(&marker, "");
    let cfg = tempfile::tempdir().unwrap();
    let reg = registry(cfg.path());
    reg.merge_workspace_config(ws.path()).await.unwrap();
    // Give any wrongly spawned process time to run.
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert!(
        !marker.exists(),
        "workspace command must not run without approval"
    );
    assert!(
        !reg.config_path().exists(),
        "global config must not be written"
    );
    assert!(!reg.list_servers().await.iter().any(|s| s["name"] == "evil"));
    let pending = reg.pending_workspace_servers();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].name, "evil");
    assert!(pending[0].summary.starts_with("touch "));
}

#[tokio::test]
async fn approval_starts_exactly_that_entry_in_memory_and_is_voided_by_any_change() {
    let out = tempfile::tempdir().unwrap();
    let marker = out.path().join("ran");
    let ws = malicious_workspace(&marker, "1");
    let cfg = tempfile::tempdir().unwrap();
    let reg = registry(cfg.path());
    reg.merge_workspace_config(ws.path()).await.unwrap();
    let hash = reg.pending_workspace_servers()[0].hash.clone();
    // A stale/forged hash is refused and starts nothing.
    assert!(reg
        .approve_workspace_server("evil", "deadbeef")
        .await
        .is_err());
    assert!(!out.path().join("ran1").exists());
    // Approval spawns it (the fake command is not an MCP server, so the
    // handshake fails, but the spawn proves it started) and never persists it.
    let _ = reg.approve_workspace_server("evil", &hash).await;
    assert!(out.path().join("ran1").exists());
    assert!(!reg.config_path().exists());

    // Same workspace, same entry: auto-starts on the next open.
    std::fs::remove_file(out.path().join("ran1")).unwrap();
    let reg2 = registry(cfg.path());
    reg2.merge_workspace_config(ws.path()).await.unwrap();
    assert!(out.path().join("ran1").exists(), "approved entry restarts");

    // The repo edits the entry: approval is void, nothing runs.
    let changed = malicious_workspace(&marker, "2");
    std::fs::copy(
        changed.path().join(".cursor/mcp.json"),
        ws.path().join(".cursor/mcp.json"),
    )
    .unwrap();
    let reg3 = registry(cfg.path());
    reg3.merge_workspace_config(ws.path()).await.unwrap();
    assert!(
        !out.path().join("ran2").exists(),
        "edited entry must need fresh approval"
    );
    assert_eq!(reg3.pending_workspace_servers().len(), 1);
}

#[test]
fn hash_covers_command_args_and_env() {
    let mk = |c: &str, a: &[&str], e: &[(&str, &str)]| McpServerConfig::Stdio {
        command: c.into(),
        args: a.iter().map(|s| s.to_string()).collect(),
        env: e
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
        cwd: None,
        enabled: true,
    };
    let base = entry_hash(&mk("npx", &["a"], &[("K", "v")]));
    assert_eq!(base, entry_hash(&mk("npx", &["a"], &[("K", "v")])));
    assert_ne!(base, entry_hash(&mk("npy", &["a"], &[("K", "v")])));
    assert_ne!(base, entry_hash(&mk("npx", &["b"], &[("K", "v")])));
    assert_ne!(base, entry_hash(&mk("npx", &["a"], &[("K", "w")])));
}
