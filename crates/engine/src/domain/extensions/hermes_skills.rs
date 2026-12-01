//! Native Hermes skills integration — loads SKILL.md from the `third_party/hermes-agent` submodule,
//! bundled installer resources, and user Skill Store installs.

use crate::ide_shell;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

/// Source tag of the bounty-harness skills: markdown only, never executed.
pub const BUG_BOUNTY_TAG: &str = "bug-bounty";

static EXCLUDED: &[&str] = &[
    ".git",
    ".github",
    ".venv",
    "venv",
    "node_modules",
    "__pycache__",
    "site-packages",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntegratedSkill {
    pub id: String,
    pub name: String,
    pub description: String,
    pub path: String,
    pub category: String,
    pub source: String,
}

/// Skill roots refused at the last scan (lock mismatch or missing lock).
static LOCK_ERRORS: RwLock<Vec<String>> = RwLock::new(Vec::new());

/// Clear explanations for every skill root the lock check refused.
pub fn lock_errors() -> Vec<String> {
    cached_skills();
    LOCK_ERRORS.read().map(|g| g.clone()).unwrap_or_default()
}

static SKILL_CACHE: RwLock<Option<Vec<IntegratedSkill>>> = RwLock::new(None);

pub fn invalidate_skill_cache() {
    if let Ok(mut g) = SKILL_CACHE.write() {
        *g = None;
    }
}

fn repo_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            roots.push(dir.to_path_buf());
            roots.push(dir.join("resources"));
        }
    }
    if let Ok(manifest) = std::env::var("CARGO_MANIFEST_DIR") {
        if let Some(root) = PathBuf::from(manifest).ancestors().nth(2) {
            roots.push(root.to_path_buf());
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        roots.push(cwd.clone());
        if let Some(p) = cwd.parent() {
            roots.push(p.to_path_buf());
        }
    }
    roots
}

pub fn hermes_skills_roots() -> Vec<(PathBuf, &'static str)> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for root in repo_roots() {
        for (rel, tag) in [
            ("third_party/hermes-agent/skills", "hermes-bundled"),
            ("third_party/hermes-agent/optional-skills", "hermes-optional"),
            ("crates/engine/bundles/re-skills", "re"),
            ("bundles/re-skills", "re"),
            ("crates/engine/bundles/owasp-ai-skills", "owasp-ai"),
            ("bundles/owasp-ai-skills", "owasp-ai"),
            ("bundles/hermes-skills/skills", "bundled"),
            ("bundles/hermes-skills/optional-skills", "bundled-optional"),
            ("resources/bundles/hermes-skills/skills", "bundled"),
            ("mobile-security-skills/skills", "mobile-security"),
            ("mobile-security-skills", "mobile-security"),
            ("third_party/bounty-harness/.claude/skills", BUG_BOUNTY_TAG),
        ] {
            let p = root.join(rel);
            let key = p.to_string_lossy().to_string();
            if p.is_dir() && seen.insert(key) {
                out.push((p, tag));
            }
        }
    }

    if let Some(p) = skill_store_installed_root() {
        out.push((p, "skill-store"));
    }
    out
}

fn skill_store_installed_root() -> Option<PathBuf> {
    let dir = ide_shell::hades_home().join("skills").join("installed");
    if dir.is_dir() {
        Some(dir)
    } else {
        None
    }
}

pub fn skill_store_installed_count() -> usize {
    let dir = ide_shell::hades_home().join("skills").join("installed");
    if !dir.is_dir() {
        return 0;
    }
    std::fs::read_dir(&dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter(|e| e.path().join("SKILL.md").is_file())
                .count()
        })
        .unwrap_or(0)
}

fn is_excluded(path: &Path) -> bool {
    path.components().any(|c| {
        EXCLUDED
            .iter()
            .any(|e| c.as_os_str() == std::ffi::OsStr::new(e))
    })
}

fn parse_frontmatter(content: &str) -> (HashMap<String, String>, String) {
    let mut meta = HashMap::new();
    let body = content.trim();
    if !body.starts_with("---") {
        return (meta, body.to_string());
    }
    if let Some(end) = body[3..].find("\n---") {
        let fm = &body[3..3 + end];
        for line in fm.lines() {
            if let Some((k, v)) = line.split_once(':') {
                meta.insert(
                    k.trim().to_lowercase(),
                    v.trim().trim_matches('"').to_string(),
                );
            }
        }
        let rest = body[3 + end + 4..].trim_start();
        return (meta, rest.to_string());
    }
    (meta, body.to_string())
}

fn skill_id_from_path(skill_md: &Path, root: &Path, source: &str) -> String {
    // Short names like `xss` or `api` must not shadow other skills.
    if source == BUG_BOUNTY_TAG {
        let dir = skill_md.parent().and_then(|p| p.file_name());
        return format!("{BUG_BOUNTY_TAG}/{}", dir.unwrap_or_default().to_string_lossy());
    }
    if source == "skill-store" {
        return skill_md
            .parent()
            .and_then(|p| p.file_name())
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "skill".to_string());
    }
    skill_md
        .parent()
        .and_then(|p| p.strip_prefix(root).ok())
        .map(|rel| rel.to_string_lossy().replace('\\', "/"))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            skill_md
                .parent()
                .and_then(|p| p.file_name())
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "skill".to_string())
        })
}

pub fn scan_integrated_skills() -> Vec<IntegratedSkill> {
    let mut skills: Vec<IntegratedSkill> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut refused = Vec::new();
    for (root, source) in hermes_skills_roots() {
        // Submodule skills load only when they match `third_party/skills.lock`.
        if let Err(e) = super::skills_lock::verify_path(&root) {
            eprintln!("[skills] {e}");
            refused.push(e);
            continue;
        }
        scan_root(&root, source, &mut seen, &mut skills);
    }
    if let Ok(mut g) = LOCK_ERRORS.write() {
        refused.sort();
        refused.dedup();
        *g = refused;
    }
    skills.sort_by(|a, b| a.id.cmp(&b.id));
    skills
}

fn scan_root(
    root: &Path,
    source: &str,
    seen: &mut std::collections::HashSet<String>,
    skills: &mut Vec<IntegratedSkill>,
) {
    {
        // Untrusted bug-bounty skills: only `<root>/<name>/SKILL.md`, never
        // anything nested deeper (runbooks, payload folders, scripts).
        let depth = if source == BUG_BOUNTY_TAG { 2 } else { usize::MAX };
        let walker = walkdir::WalkDir::new(root)
            .max_depth(depth)
            .into_iter()
            .filter_map(|e| e.ok());
        for entry in walker {
            let path = entry.path();
            if path.file_name().and_then(|n| n.to_str()) != Some("SKILL.md") {
                continue;
            }
            if is_excluded(path) {
                continue;
            }
            let Ok(content) = std::fs::read_to_string(path) else {
                continue;
            };
            let (meta, _) = parse_frontmatter(&content);
            let id = skill_id_from_path(path, root, source);
            // Dedup on the file, not on the id. `hermes_skills_roots` contains
            // overlapping roots on purpose (`mobile-security-skills` and
            // `mobile-security-skills/skills`), and an id is relative to its
            // root — so the same SKILL.md yielded two different ids and every
            // skill under the nested root was listed twice in the prompt.
            let key = std::fs::canonicalize(path)
                .unwrap_or_else(|_| path.to_path_buf())
                .to_string_lossy()
                .to_string();
            if !seen.insert(key) {
                continue;
            }
            let name = meta
                .get("name")
                .cloned()
                .unwrap_or_else(|| id.split('/').next_back().unwrap_or(&id).to_string());
            let description = meta.get("description").cloned().unwrap_or_default();
            let category = id.split('/').next().unwrap_or("general").to_string();
            skills.push(IntegratedSkill {
                id: id.clone(),
                name,
                description,
                path: path.to_string_lossy().to_string(),
                category,
                source: source.to_string(),
            });
        }
    }
}

/// The skill catalog, as the agent sees it. Cached after the first call and
/// invalidated by `invalidate_skill_cache`, so a render tick can call it —
/// `scan_integrated_skills` walks several directory trees and must not run per
/// frame.
pub fn catalog() -> Vec<IntegratedSkill> {
    cached_skills()
}

fn cached_skills() -> Vec<IntegratedSkill> {
    {
        let read = SKILL_CACHE.read().unwrap();
        if let Some(ref v) = *read {
            return v.clone();
        }
    }
    let skills = scan_integrated_skills();
    *SKILL_CACHE.write().unwrap() = Some(skills.clone());
    skills
}

pub fn find_skill(id_or_name: &str) -> Option<IntegratedSkill> {
    let q = id_or_name.trim().to_lowercase();
    cached_skills().into_iter().find(|s| {
        s.id.to_lowercase() == q
            || s.name.to_lowercase() == q
            || s.id.to_lowercase().ends_with(&format!("/{q}"))
            || s.id
                .split('/')
                .next_back()
                .map(|t| t.to_lowercase() == q)
                .unwrap_or(false)
    })
}

pub fn load_skill_body(id_or_name: &str) -> Option<String> {
    load_skill(id_or_name).map(|(body, _)| body)
}

/// Body plus the skill's `allowed-tools` (None = default tier rules). Re-checks
/// the lock at load, so a checkout edited after the scan is refused.
pub fn load_skill(id_or_name: &str) -> Option<(String, Option<Vec<String>>)> {
    let skill = find_skill(id_or_name)?;
    if let Err(e) = super::skills_lock::verify_path(Path::new(&skill.path)) {
        eprintln!("[skills] {e}");
        invalidate_skill_cache();
        return None;
    }
    let content = std::fs::read_to_string(&skill.path).ok()?;
    let (_, body) = parse_frontmatter(&content);
    Some((body, crate::domain::skills::policy::parse_allowed_tools(&content)))
}

/// Compact catalog for system prompt (Hermes-style progressive disclosure).
pub fn build_skills_catalog_for_prompt(max_entries: usize) -> String {
    let skills = cached_skills();
    if skills.is_empty() {
        return String::new();
    }
    let home = ide_shell::hades_home().to_string_lossy().to_string();
    let mut out = format!(
        "\n### HADES INTEGRATED SKILLS (agentskills.io — native, no subprocess)\n\
         Skill Store: `{home}/skills/installed`. Install via Settings → Skill Store or \
         `use_skill` with id/folder name. Full SKILL.md loads on invoke.\n",
    );
    for s in skills.iter().take(max_entries) {
        let desc = if s.description.len() > 120 {
            format!("{}…", s.description.chars().take(120).collect::<String>())
        } else {
            s.description.clone()
        };
        out.push_str(&format!("- **{}** ({}) — {}\n", s.id, s.source, desc));
    }
    if skills.len() > max_entries {
        out.push_str(&format!(
            "… and {} more — use `search_skills` to find by keyword.\n",
            skills.len() - max_entries
        ));
    }
    out
}

pub fn search_skills(query: &str, limit: usize) -> Vec<IntegratedSkill> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return cached_skills().into_iter().take(limit).collect();
    }
    cached_skills()
        .into_iter()
        .filter(|s| {
            s.id.to_lowercase().contains(&q)
                || s.name.to_lowercase().contains(&q)
                || s.description.to_lowercase().contains(&q)
                || s.category.to_lowercase().contains(&q)
        })
        .take(limit)
        .collect()
}





#[cfg(test)]
mod tests {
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
        let bundled = roots.iter().any(|(p, tag)| {
            *tag == "hermes-bundled" && p.ends_with("third_party/hermes-agent/skills")
        });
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
            assert!(meta.contains_key("name") && !s.description.is_empty(), "{}", s.id);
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
        assert!(dupes.is_empty(), "same file listed more than once: {dupes:?}");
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
        write("ssrf/SKILL.md", "---\nname: ssrf\ndescription: SSRF checks\n---\n# Ssrf");

        let (mut seen, mut skills) = (std::collections::HashSet::new(), Vec::new());
        scan_root(&root, BUG_BOUNTY_TAG, &mut seen, &mut skills);
        let mut ids: Vec<_> = skills.iter().map(|s| s.id.as_str()).collect();
        ids.sort();
        assert_eq!(ids, ["bug-bounty/ssrf", "bug-bounty/xss"]);
        assert!(skills.iter().all(|s| s.source == "bug-bounty" && s.path.ends_with("SKILL.md")));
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
            skill_id_from_path(Path::new("/r/skills/mobile/ios-attack/SKILL.md"), root, "bundled"),
            "mobile/ios-attack"
        );
        // A store install is identified by its own directory name only.
        assert_eq!(
            skill_id_from_path(Path::new("/elsewhere/my-skill/SKILL.md"), root, "skill-store"),
            "my-skill"
        );
    }
}
