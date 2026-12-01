//! Native Hermes skills integration — loads SKILL.md from the `third_party/hermes-agent` submodule,
//! bundled installer resources, and user Skill Store installs.

use super::skill_packs;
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
            (
                "third_party/hermes-agent/optional-skills",
                "hermes-optional",
            ),
            ("crates/engine/bundles/re-skills", "re"),
            ("bundles/re-skills", "re"),
            ("crates/engine/bundles/dev-skills", "dev"),
            ("bundles/dev-skills", "dev"),
            ("crates/engine/bundles/owasp-ai-skills", "owasp-ai"),
            ("bundles/owasp-ai-skills", "owasp-ai"),
            ("bundles/hermes-skills/skills", "bundled"),
            ("bundles/hermes-skills/optional-skills", "bundled-optional"),
            ("resources/bundles/hermes-skills/skills", "bundled"),
            (
                "crates/engine/bundles/mobile-security-skills/skills",
                "mobile-security",
            ),
            (
                "crates/engine/bundles/mobile-security-skills",
                "mobile-security",
            ),
            ("bundles/mobile-security-skills/skills", "mobile-security"),
            ("bundles/mobile-security-skills", "mobile-security"),
            ("third_party/bounty-harness/.claude/skills", BUG_BOUNTY_TAG),
        ] {
            let p = root.join(rel);
            let key = p.to_string_lossy().to_string();
            if p.is_dir() && seen.insert(key) {
                out.push((p, tag));
            }
        }
        out.extend(
            pack_roots_under(&root)
                .into_iter()
                .filter(|(p, _)| seen.insert(p.to_string_lossy().to_string())),
        );
    }

    if let Some(p) = skill_store_installed_root() {
        out.push((p, "skill-store"));
    }
    out
}

/// Skill roots of the cybersecurity packs checked out under `<repo>/third_party`.
pub fn pack_roots_under(repo: &Path) -> Vec<(PathBuf, &'static str)> {
    skill_packs::PACK_ROOTS
        .iter()
        .map(|p| {
            let base = repo.join("third_party").join(p.dir);
            (
                if p.sub.is_empty() {
                    base
                } else {
                    base.join(p.sub)
                },
                p.tag,
            )
        })
        .filter(|(p, _)| p.is_dir())
        .collect()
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

pub(crate) fn parse_frontmatter(content: &str) -> (HashMap<String, String>, String) {
    let mut meta = HashMap::new();
    let body = content.trim();
    if !body.starts_with("---") {
        return (meta, body.to_string());
    }
    if let Some(end) = body[3..].find("\n---") {
        let fm = &body[3..3 + end];
        let mut last: Option<String> = None;
        for line in fm.lines() {
            // An indented plain-scalar continuation (`description: a\n  b`) belongs to the previous key.
            if line.starts_with([' ', '\t']) && !line.trim_start().starts_with('-') {
                if let Some(v) = last.as_ref().and_then(|k| meta.get_mut(k)) {
                    let more = line.trim().trim_matches('"');
                    let folded = matches!(v.as_str(), ">" | "|" | ">-" | "|-");
                    if folded || v.is_empty() {
                        *v = more.to_string();
                    } else if !more.contains(": ") {
                        v.push(' ');
                        v.push_str(more);
                    }
                    continue;
                }
            }
            if let Some((k, v)) = line.split_once(':') {
                let k = k.trim().to_lowercase();
                meta.insert(k.clone(), v.trim().trim_matches('"').to_string());
                last = Some(k);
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
        return format!(
            "{BUG_BOUNTY_TAG}/{}",
            dir.unwrap_or_default().to_string_lossy()
        );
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
    scan_roots(hermes_skills_roots())
}

/// Scan the given `(root, source tag)` list. Each submodule is lock-checked
/// once per scan, however many of its roots are listed.
pub(crate) fn scan_roots(roots: Vec<(PathBuf, &'static str)>) -> Vec<IntegratedSkill> {
    let mut skills: Vec<IntegratedSkill> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut refused = Vec::new();
    let mut verdicts: HashMap<PathBuf, Result<(), String>> = HashMap::new();
    for (root, source) in roots {
        // Submodule skills load only when they match `third_party/skills.lock`.
        let key = super::skills_lock::submodule_dir(&root).unwrap_or_else(|| root.clone());
        let verdict = verdicts
            .entry(key)
            .or_insert_with(|| super::skills_lock::verify_path(&root));
        if let Err(e) = verdict {
            eprintln!("[skills] {e}");
            refused.push(e.clone());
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
        let pack = skill_packs::pack_for_root(root);
        let depth = if source == BUG_BOUNTY_TAG {
            2
        } else if pack.is_some() {
            5
        } else {
            usize::MAX
        };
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
            let mut source = source;
            let mut id = skill_id_from_path(path, root, source);
            if let Some(p) = pack {
                let dir = path
                    .parent()
                    .and_then(|d| d.file_name())
                    .map(|n| n.to_string_lossy().to_string());
                let dir = dir.unwrap_or_default();
                source = skill_packs::tag_for(p, &dir);
                id = format!("{}/{dir}", p.prefix);
            }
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
    load_from(&find_skill(id_or_name)?)
}

pub(crate) fn load_from(skill: &IntegratedSkill) -> Option<(String, Option<Vec<String>>)> {
    if let Err(e) = super::skills_lock::verify_path(Path::new(&skill.path)) {
        eprintln!("[skills] {e}");
        invalidate_skill_cache();
        return None;
    }
    let content = std::fs::read_to_string(&skill.path).ok()?;
    let (_, body) = parse_frontmatter(&content);
    // Pack-declared `allowed-tools` are not trusted: only `name` and
    // `description` of a pack's frontmatter mean anything here.
    let allowed = if skill_packs::is_pack_source(&skill.source) {
        None
    } else {
        crate::domain::skills::policy::parse_allowed_tools(&content)
    };
    Some((skill_packs::with_scope_rule(skill, body), allowed))
}

/// Compact catalog for the system prompt (progressive disclosure). Skills of
/// the cybersecurity packs are summarised as tags with counts and found with
/// `search_skills`; listing them would cost tokens on every turn.
pub fn build_skills_catalog_for_prompt(max_entries: usize) -> String {
    let home = ide_shell::hades_home().to_string_lossy().to_string();
    render_catalog(&cached_skills(), &home, max_entries)
}

pub(crate) fn render_catalog(skills: &[IntegratedSkill], home: &str, max_entries: usize) -> String {
    if skills.is_empty() {
        return String::new();
    }
    let (packs, listed): (Vec<_>, Vec<_>) = skills
        .iter()
        .partition(|s| skill_packs::is_pack_source(&s.source));
    let mut out = format!(
        "\n### HADES INTEGRATED SKILLS (agentskills.io — native, no subprocess)\n\
         Skill Store: `{home}/skills/installed`. Install via Settings → Skill Store or \
         `use_skill` with id/folder name. Full SKILL.md loads on invoke.\n",
    );
    for s in listed.iter().take(max_entries) {
        let desc = if s.description.len() > 120 {
            format!("{}…", s.description.chars().take(120).collect::<String>())
        } else {
            s.description.clone()
        };
        out.push_str(&format!("- **{}** ({}) — {}\n", s.id, s.source, desc));
    }
    if listed.len() > max_entries {
        out.push_str(&format!(
            "… and {} more — use `search_skills` to find by keyword.\n",
            listed.len() - max_entries
        ));
    }
    if !packs.is_empty() {
        let tags: Vec<String> = skill_packs::tag_counts(skills)
            .iter()
            .map(|(t, n)| format!("{t} {n}"))
            .collect();
        out.push_str(&format!(
            "Security skill tags: {}. Not listed: call `search_skills` {{query, tag?, limit?}} for the top matches, \
             then `use_skill` with the id. `offense` and `bounty` skills apply only to in-scope, approved targets.\n",
            tags.join(", ")
        ));
    }
    out
}

/// `search_skills` tool arguments (`query`, `tag`, `limit`) to compact JSON matches.
pub fn search_json(args: &serde_json::Value) -> serde_json::Value {
    let query = args.get("query").and_then(|v| v.as_str()).unwrap_or("");
    let tag = args
        .get("tag")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|t| !t.is_empty());
    let limit = args
        .get("limit")
        .and_then(|v| v.as_u64())
        .unwrap_or(8)
        .clamp(1, 25) as usize;
    let hits = search_skills(query, tag, limit).into_iter().map(|s| {
        let desc: String = s.description.chars().take(110).collect();
        serde_json::json!({ "id": s.id, "tag": s.source, "description": desc })
    });
    hits.collect()
}

/// Top-`limit` skills for `query` (ranked), optionally within one source `tag`.
pub fn search_skills(query: &str, tag: Option<&str>, limit: usize) -> Vec<IntegratedSkill> {
    skill_packs::find(&cached_skills(), query, tag, limit)
}

#[cfg(test)]
#[path = "hermes_skills_tests.rs"]
mod tests;
