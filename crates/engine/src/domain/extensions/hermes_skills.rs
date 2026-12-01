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
#[path = "hermes_skills_tests.rs"]
mod tests;
