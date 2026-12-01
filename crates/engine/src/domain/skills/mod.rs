//! Agent skills — `SKILL.md` files with YAML frontmatter, discovered from the
//! workspace and made available to the agent via the `search_skills` / `skill`
//! tools.
//!
//! Layout (either directory is scanned):
//! ```text
//! <workspace>/.claude/skills/<name>/SKILL.md
//! <workspace>/.agent/skills/<name>/SKILL.md
//! ```
//!
//! Frontmatter is a leading `---` block. `name`, `description` and
//! `allowed-tools` are read; `name` falls back to the directory name.
//!
//! Workspace skills are untrusted input (a cloned repo can ship them): none is
//! loaded, and no description reaches the prompt, until the user approves that
//! exact content hash (see [`trust`]). `allowed-tools` can only narrow the tool
//! set (see [`policy`]).

use std::fs;
use std::path::{Path, PathBuf};

pub mod approve;
pub mod hash;
pub mod policy;
pub mod trust;

use trust::SkillTrust;

const SKILL_DIRS: &[&str] = &[".claude/skills", ".agent/skills"];

#[derive(Debug, Clone, serde::Serialize)]
pub struct SkillMeta {
    pub name: String,
    pub description: String,
    /// Absolute path to the SKILL.md.
    pub path: String,
    /// Content hash of the whole skill directory; the approval key.
    pub hash: String,
    /// False until the user approved this hash. Unapproved skills have an
    /// empty `description` and cannot be loaded.
    pub approved: bool,
    /// `allowed-tools` frontmatter; `None` means default tier rules.
    pub allowed_tools: Option<Vec<String>>,
}

/// Why a skill could not be loaded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkillError {
    NotFound,
    /// Workspace skill whose content hash the user has not approved.
    NeedsApproval {
        name: String,
        hash: String,
    },
}

/// All skills discoverable under `workspace_root`. De-duplicated by name
/// (`.claude/skills` wins over `.agent/skills` on a clash).
pub fn discover(workspace_root: &Path) -> Vec<SkillMeta> {
    discover_with(workspace_root, &SkillTrust::default_store())
}

pub fn discover_with(workspace_root: &Path, trust: &SkillTrust) -> Vec<SkillMeta> {
    let mut out: Vec<SkillMeta> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();

    for rel in SKILL_DIRS {
        let base = workspace_root.join(rel);
        let Ok(entries) = fs::read_dir(&base) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                continue;
            }
            let dir_name = entry.file_name().to_string_lossy().to_string();
            let md = entry.path().join("SKILL.md");
            let Ok(text) = fs::read_to_string(&md) else {
                continue;
            };
            // A tree we cannot hash (symlink, unreadable file) is not loadable.
            let Ok(hash) = hash::hash_dir(&entry.path()) else {
                continue;
            };
            let (name, description) = parse_frontmatter(&text, &dir_name);
            let approved = trust.is_approved(&hash);
            if seen.insert(name.clone()) {
                out.push(SkillMeta {
                    name,
                    description: if approved { description } else { String::new() },
                    path: md.to_string_lossy().into_owned(),
                    allowed_tools: policy::parse_allowed_tools(&text).filter(|_| approved),
                    hash,
                    approved,
                });
            }
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Skills whose name or description contains `query` (case-insensitive).
/// Empty query returns everything.
pub fn search(workspace_root: &Path, query: &str) -> Vec<SkillMeta> {
    search_with(workspace_root, query, &SkillTrust::default_store())
}

pub fn search_with(workspace_root: &Path, query: &str, trust: &SkillTrust) -> Vec<SkillMeta> {
    let q = query.trim().to_lowercase();
    discover_with(workspace_root, trust)
        .into_iter()
        .filter(|s| {
            q.is_empty()
                || s.name.to_lowercase().contains(&q)
                || s.description.to_lowercase().contains(&q)
        })
        .collect()
}

/// The SKILL.md body (frontmatter stripped) of an APPROVED skill.
pub fn load_body(workspace_root: &Path, name: &str) -> Option<String> {
    load_body_with(workspace_root, name, &SkillTrust::default_store())
        .ok()
        .map(|(b, _)| b)
}

/// Body plus its `allowed-tools`, or why it cannot be loaded. The hash is
/// re-checked after reading, so an edit between listing and loading is refused.
pub fn load_body_with(
    workspace_root: &Path,
    name: &str,
    trust: &SkillTrust,
) -> Result<(String, Option<Vec<String>>), SkillError> {
    let want = name.trim();
    let meta = discover_with(workspace_root, trust)
        .into_iter()
        .find(|s| s.name == want)
        .ok_or(SkillError::NotFound)?;
    if !meta.approved {
        return Err(SkillError::NeedsApproval {
            name: meta.name,
            hash: meta.hash,
        });
    }
    let text = fs::read_to_string(PathBuf::from(&meta.path)).map_err(|_| SkillError::NotFound)?;
    let dir = Path::new(&meta.path).parent().unwrap_or(Path::new("."));
    if hash::hash_dir(dir).ok().as_deref() != Some(meta.hash.as_str()) {
        return Err(SkillError::NotFound);
    }
    Ok((
        strip_frontmatter(&text).trim().to_string(),
        meta.allowed_tools,
    ))
}

/// One `skill(name) — description` line per skill, for a system-prompt catalog.
pub fn catalog(workspace_root: &Path) -> String {
    catalog_with(workspace_root, &SkillTrust::default_store())
}

/// Only approved skills appear: unapproved text must not reach the prompt.
pub fn catalog_with(workspace_root: &Path, trust: &SkillTrust) -> String {
    let mut skills = discover_with(workspace_root, trust);
    skills.retain(|s| s.approved);
    if skills.is_empty() {
        return String::new();
    }
    let mut s = String::from("## Skills\n\nCall `skill({\"name\": \"<name>\"})` to load one:\n\n");
    for k in &skills {
        s.push_str("  ");
        s.push_str(&k.name);
        if !k.description.is_empty() {
            s.push_str(" — ");
            s.push_str(first_line(&k.description));
        }
        s.push('\n');
    }
    s
}

// ── frontmatter parsing ─────────────────────────────────────────────────────

fn parse_frontmatter(text: &str, dir_name: &str) -> (String, String) {
    let mut name = dir_name.to_string();
    let mut description = String::new();
    if let Some(fm) = frontmatter_block(text) {
        for line in fm.lines() {
            let line = line.trim();
            if let Some(v) = line.strip_prefix("name:") {
                name = unquote(v.trim());
            } else if let Some(v) = line.strip_prefix("description:") {
                description = unquote(v.trim());
            }
        }
    }
    (name, description)
}

/// Contents between the leading `---` fences, if present.
fn frontmatter_block(text: &str) -> Option<&str> {
    let rest = text.strip_prefix("---")?.trim_start_matches(['\r', '\n']);
    // `---` alone stripped; now find the closing fence.
    let end = rest.find("\n---")?;
    Some(&rest[..end])
}

fn strip_frontmatter(text: &str) -> &str {
    if let Some(rest) = text.strip_prefix("---") {
        if let Some(pos) = rest.find("\n---") {
            let after = &rest[pos + 4..];
            return after.trim_start_matches(['-', '\r', '\n']);
        }
    }
    text
}

fn unquote(s: &str) -> String {
    let s = s.trim();
    s.strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .or_else(|| s.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
        .unwrap_or(s)
        .to_string()
}

fn first_line(s: &str) -> &str {
    s.split(['\n', '.']).next().unwrap_or(s).trim()
}

#[cfg(test)]
mod tests;
