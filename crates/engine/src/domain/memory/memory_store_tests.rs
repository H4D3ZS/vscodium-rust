use super::*;

/// Build a minimal `.aim` file with one slot so `load_from_path` can restore it.
async fn write_aim(root: &std::path::Path, tag: &str) {
    let path = root.join(".aim").join("memory.aim");
    tokio::fs::create_dir_all(path.parent().unwrap())
        .await
        .unwrap();
    let snapshot = KortexSnapshot {
        slots: vec![SemanticSlot {
            id: format!("slot-{tag}"),
            category: "code".to_string(),
            content: format!("{} knowledge", tag),
            tags: vec![tag.to_string()],
            metadata: None,
            timestamp: 0,
        }],
        entities: HashMap::new(),
        session_messages: Vec::new(),
        symbol_graph: SymbolGraph::default(),
        project_tree: vec![format!("{}.rs", tag)],
        project_metadata: HashMap::new(),
    };
    let header = json!({ "kortex": snapshot });
    let bytes = serde_json::to_vec(&header).unwrap();
    tokio::fs::write(&path, bytes).await.unwrap();
}

#[tokio::test]
async fn switching_projects_never_leaks_previous_slots() {
    let tmp = std::env::temp_dir().join(format!("aim-mount-test-{}", uuid::Uuid::new_v4()));
    let p1 = tmp.join("project-1");
    let p2 = tmp.join("project-2");
    let p3 = tmp.join("project-fresh"); // no .aim at all
    write_aim(&p1, "one").await;
    write_aim(&p2, "two").await;

    let store = MemoryStore::new();

    // Mount project 1 → only its slot is live.
    store.mount_project(Some(p1.clone())).await;
    let slots = store.slots.read().await;
    assert_eq!(slots.len(), 1);
    assert!(slots[0].content.contains("one"), "project-1 slot missing");
    drop(slots);

    // Switch to project 2 → project-1 knowledge must NOT bleed through.
    store.mount_project(Some(p2.clone())).await;
    let slots = store.slots.read().await;
    assert_eq!(slots.len(), 1);
    assert!(
        slots[0].content.contains("two"),
        "expected project-2 slot, got {:?}",
        slots
    );
    let tree = store.project_tree.read().await;
    assert!(
        tree.iter().any(|p| p.contains("two")),
        "project-2 tree missing"
    );
    assert!(
        tree.iter().all(|p| p.contains("two")),
        "stale project-1 tree leaked"
    );
    drop(slots);
    drop(tree);

    // Switch to a folder with NO .aim → must be a clean empty slate, NOT project-2's.
    store.mount_project(Some(p3.clone())).await;
    assert_eq!(
        store.slots.read().await.len(),
        0,
        "fresh folder inherited stale slots"
    );
    assert_eq!(store.messages.read().await.len(), 0);
    assert_eq!(store.project_tree.read().await.len(), 0);

    let _ = tokio::fs::remove_dir_all(&tmp).await;
}
