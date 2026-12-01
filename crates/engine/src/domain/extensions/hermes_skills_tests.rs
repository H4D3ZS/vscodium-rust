use super::*;

/// Frontmatter is what the model sees in the catalog, so the shapes real
/// `SKILL.md` files use have to parse. Deliberately not asserting that any
/// particular file exists on disk: a test demanding a file in the workspace
/// root is exactly how `jbops` ended up permanently red on non-Windows
/// hosts.
#[test]
fn frontmatter_parses_the_shapes_real_skills_use() {
    let (meta, body) = parse_frontmatter(
        "---\nname: app-builder\ndescription: \"Use when building an app\"\n---\n\n# App Builder\n\nBody.",
    );
    assert_eq!(meta.get("name").unwrap(), "app-builder");
    // Surrounding quotes are stripped; the description is prose for the model.
    assert_eq!(meta.get("description").unwrap(), "Use when building an app");
    assert!(body.starts_with("# App Builder"), "{body:?}");

    // Keys are case-insensitive, and a value may contain colons.
    let (meta, _) = parse_frontmatter("---\nName: X\nwhen_to_use: a: b\n---\nbody");
    assert_eq!(meta.get("name").unwrap(), "X");
    assert_eq!(meta.get("when_to_use").unwrap(), "a: b");
}

#[test]
fn a_file_without_frontmatter_is_all_body() {
    let (meta, body) = parse_frontmatter("# Just markdown\n\ntext");
    assert!(meta.is_empty());
    assert_eq!(body, "# Just markdown\n\ntext");

    // An unterminated block is not treated as frontmatter either, rather
    // than swallowing the whole file as metadata.
    let (meta, body) = parse_frontmatter("---\nname: x\nstill going");
    assert!(meta.is_empty(), "{meta:?}");
    assert!(body.contains("still going"));
}

/// The bundled skills come from the pinned `third_party/hermes-agent`
/// submodule (fetched by `cargo xtask setup --only hermes-skills`). If the
/// pin or the root list breaks, the catalog silently drops them and the
/// agent can no longer load them by name.
#[test]
fn the_repo_bundled_skills_are_discoverable() {
    let roots = hermes_skills_roots();
    let bundled = roots
        .iter()
        .any(|(p, tag)| *tag == "hermes-bundled" && p.ends_with("third_party/hermes-agent/skills"));
    assert!(
        bundled,
        "hermes skills not found among {roots:?}; run `cargo xtask setup --only hermes-skills`"
    );

    let names: Vec<String> = scan_integrated_skills()
        .into_iter()
        .map(|s| s.name)
        .collect();
    for expected in ["codex", "pdf", "computer-use"] {
        assert!(
            names.iter().any(|n| n == expected),
            "{expected} missing from {names:?}"
        );
    }
}

/// The extension-porting skill is discoverable from the repo bundle and stays
/// in sync with the real WIT/SDK names it cites.
#[test]
fn dev_skills_bundle_lists_port_vscode_extension() {
    let skill = scan_integrated_skills()
        .into_iter()
        .find(|s| s.source == "dev" && s.name == "port-vscode-extension")
        .expect("port-vscode-extension missing from the dev bundle");
    assert!(!skill.description.is_empty());
    let text = std::fs::read_to_string(&skill.path).unwrap();
    assert!(text.lines().count() <= 150);
    for api in [
        "ctx.command",
        "status_item",
        "publish_diagnostics",
        "http_get",
        "#[extension]",
        "License",
    ] {
        assert!(text.contains(api), "skill does not mention {api}");
    }
}

/// The OWASP AI hunting pack loads from the repo bundle, and every skill
/// has frontmatter plus the engagement-scope authorization rule.
#[test]
fn owasp_ai_pack_loads_with_frontmatter_and_authorization_rule() {
    let skills: Vec<_> = scan_integrated_skills()
        .into_iter()
        .filter(|s| s.source == "owasp-ai")
        .collect();
    for want in [
        "owasp-ai-hunting",
        "owasp-llm-top10",
        "owasp-agentic-top10",
        "owasp-agentic-skills-top10",
    ] {
        assert!(skills.iter().any(|s| s.name == want), "missing {want}");
    }
    for s in &skills {
        let text = std::fs::read_to_string(&s.path).unwrap();
        let (meta, body) = parse_frontmatter(&text);
        assert!(
            meta.contains_key("name") && !s.description.is_empty(),
            "{}",
            s.id
        );
        assert!(
            body.contains("Authorization rule") && body.contains("domain/security/scope"),
            "{} lacks the authorization rule",
            s.id
        );
        assert!(text.lines().count() <= 150, "{} over 150 lines", s.id);
    }
}

/// Overlapping roots must not double-list a skill: the catalog goes into
/// every prompt, so a duplicate costs tokens on every single turn and gives
/// the model two entries for one skill.
#[test]
fn overlapping_roots_do_not_list_a_skill_twice() {
    let all = scan_integrated_skills();
    let mut by_path: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for s in &all {
        *by_path.entry(s.path.as_str()).or_default() += 1;
    }
    let dupes: Vec<_> = by_path.iter().filter(|(_, n)| **n > 1).collect();
    assert!(
        dupes.is_empty(),
        "same file listed more than once: {dupes:?}"
    );
}

/// Only `<root>/<name>/SKILL.md` of the bounty-harness checkout is loaded,
/// tagged `bug-bounty`; scripts, payloads and nested files are not.
#[test]
fn bounty_harness_skills_load_tagged_and_nothing_deeper() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join(".claude/skills");
    let write = |rel: &str, text: &str| {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write("xss/SKILL.md", "# Xss\n\nCross-site scripting.");
    write("xss/scripts/exploit.py", "print('never run')");
    write("xss/runbooks/SKILL.md", "# nested, must be ignored");
    write(
        "ssrf/SKILL.md",
        "---\nname: ssrf\ndescription: SSRF checks\n---\n# Ssrf",
    );

    let (mut seen, mut skills) = (std::collections::HashSet::new(), Vec::new());
    scan_root(&root, BUG_BOUNTY_TAG, &mut seen, &mut skills);
    let mut ids: Vec<_> = skills.iter().map(|s| s.id.as_str()).collect();
    ids.sort();
    assert_eq!(ids, ["bug-bounty/ssrf", "bug-bounty/xss"]);
    assert!(skills
        .iter()
        .all(|s| s.source == "bug-bounty" && s.path.ends_with("SKILL.md")));
    let ssrf = skills.iter().find(|s| s.name == "ssrf").unwrap();
    assert_eq!(ssrf.description, "SSRF checks");
}

#[test]
fn the_skill_id_is_its_path_under_the_root() {
    let root = Path::new("/r/skills");
    assert_eq!(
        skill_id_from_path(Path::new("/r/skills/app-builder/SKILL.md"), root, "bundled"),
        "app-builder"
    );
    // Nested skills keep their namespace, so two roots cannot collide.
    assert_eq!(
        skill_id_from_path(
            Path::new("/r/skills/mobile/ios-attack/SKILL.md"),
            root,
            "bundled"
        ),
        "mobile/ios-attack"
    );
    // A store install is identified by its own directory name only.
    assert_eq!(
        skill_id_from_path(
            Path::new("/elsewhere/my-skill/SKILL.md"),
            root,
            "skill-store"
        ),
        "my-skill"
    );
}

/// Packs fold long descriptions over indented lines; the catalog and
/// `search_skills` must see the whole sentence, not `>` or the first line.
#[test]
fn indented_continuation_lines_extend_the_description() {
    let (meta, body) = parse_frontmatter(
        "---\nname: ir\ndescription: Designs runbooks\n  with decision trees,\n  and escalation.\ntags:\n- IR\nlicense: MIT\n---\nBody",
    );
    assert_eq!(
        meta["description"],
        "Designs runbooks with decision trees, and escalation."
    );
    assert_eq!(meta["license"], "MIT");
    assert_eq!(body, "Body");
    let (meta, _) = parse_frontmatter("---\nname: x\ndescription: >\n  Folded text\n---\nb");
    assert_eq!(meta["description"], "Folded text");
}

/// The mobile-security bundle ships inside this crate (`bundles/`), so unlike a
/// workspace-root file it is always present. Guards its root path after moves.
#[test]
fn bundled_mobile_security_skills_are_discovered() {
    let roots = hermes_skills_roots();
    assert!(
        roots.iter().any(|(p, tag)| *tag == "mobile-security"
            && p.ends_with("crates/engine/bundles/mobile-security-skills/skills")),
        "{roots:?}"
    );
    let skills = scan_roots(
        roots
            .into_iter()
            .filter(|(_, t)| *t == "mobile-security")
            .collect(),
    );
    assert!(!skills.is_empty(), "no mobile-security skills found");
}
