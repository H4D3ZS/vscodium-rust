//! Unified IDE workspace compatibility: Cursor + Kiro + Antigravity conventions.
//!
//! Binary installs (`cursor/`, `Kiro/`, `Antigravity_IDE/`) are reference-only;
//! this module implements their on-disk project layouts in the Tauri backend.

use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

pub use crate::cursor_compat::{
    append_debug_log, create_worktree, ensure_scaffold as ensure_cursor_scaffold,
    format_environment_for_prompt, format_rules_for_prompt, list_worktrees, load_cursor_rules,
    load_environment, load_workspace_mcp, parse_mdc, scan_project as scan_cursor_project,
    CursorEnvironment, CursorIgnoreSet, CursorProjectScan, CursorRule, CursorWorktreeInfo,
    IgnoreScope,
};

// ── Kiro steering (`.kiro/steering/` + `.agent/steering/`) ───────────────────

#[derive(Debug, Clone, Serialize)]
pub struct SteeringDoc {
    pub name: String,
    pub content: String,
    pub path: String,
    pub source: String, // "kiro" | "agent"
}

pub fn load_steering_docs(root: &Path) -> Vec<SteeringDoc> {
    let mut docs = Vec::new();
    for (source, rel) in [("kiro", ".kiro/steering"), ("agent", ".agent/steering")] {
        let dir = root.join(rel);
        if !dir.is_dir() {
            continue;
        }
        if let Ok(entries) = fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if !p.is_file() {
                    continue;
                }
                let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
                if ext != "md" && ext != "mdc" {
                    continue;
                }
                if let Ok(content) = fs::read_to_string(&p) {
                    docs.push(SteeringDoc {
                        name: p.file_stem().unwrap_or_default().to_string_lossy().to_string(),
                        content,
                        path: p.to_string_lossy().to_string(),
                        source: source.to_string(),
                    });
                }
            }
        }
    }
    docs
}

pub fn format_steering_for_prompt(docs: &[SteeringDoc]) -> String {
    if docs.is_empty() {
        return String::new();
    }
    let mut out = String::from("\n### PROJECT STEERING (Kiro / Antigravity):\n");
    out.push_str("*(Always active — follow for every response.)*\n");
    for d in docs.iter().take(12) {
        out.push_str(&format!("\n#### {} [{}]\n{}\n", d.name, d.source, d.content.trim()));
    }
    out
}

// ── Kiro hooks (`.hooks/*.json`, `.kiro/hooks/*.json`) ──────────────────────

fn default_hook_enabled() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KiroHook {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub comment: Option<String>,
    pub when: KiroHookWhen,
    pub then: KiroHookThen,
    #[serde(default = "default_hook_enabled")]
    pub enabled: bool,
    #[serde(default)]
    pub file_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum KiroHookWhen {
    FileEdited { pattern: String, #[serde(default)] scope_id: Option<String> },
    FileCreated { pattern: String },
    FileDeleted { pattern: String },
    UserTriggered,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum KiroHookThen {
    AskAgent { prompt: String, #[serde(default)] prompt_id: Option<String> },
    Alert { message: String },
}

fn hook_dirs(root: &Path) -> Vec<PathBuf> {
    vec![root.join(".hooks"), root.join(".kiro").join("hooks")]
}

pub fn load_kiro_hooks(root: &Path) -> Result<Vec<KiroHook>> {
    let mut hooks = Vec::new();
    for dir in hook_dirs(root) {
        if !dir.is_dir() {
            continue;
        }
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            if p.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let raw = fs::read_to_string(&p)?;
            let mut hook: KiroHook = serde_json::from_str(&raw)?;
            hook.file_path = Some(p.to_string_lossy().to_string());
            if hook.id.is_none() {
                hook.id = Some(p.file_stem().unwrap_or_default().to_string_lossy().to_string());
            }
            hooks.push(hook);
        }
    }
    Ok(hooks)
}


// ── MCP merge sources ─────────────────────────────────────────────────────────

pub fn workspace_mcp_paths(root: &Path) -> Vec<PathBuf> {
    vec![
        root.join(".cursor").join("mcp.json"),
        root.join(".kiro").join("settings").join("mcp.json"),
    ]
}

pub fn load_mcp_from_path(path: &Path) -> Option<Value> {
    if !path.is_file() {
        return None;
    }
    fs::read_to_string(path).ok().and_then(|s| serde_json::from_str(&s).ok())
}

// ── Antigravity layout scan ───────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize)]
pub struct AntigravityLayoutScan {
    pub workflows_count: usize,
    pub specs_root_count: usize,
    pub kiro_specs_count: usize,
    pub rules_count: usize,
    pub has_state: bool,
}

pub fn scan_antigravity_layout(root: &Path) -> AntigravityLayoutScan {
    let workflows = [".agent/workflows", ".agents/workflows"]
        .iter()
        .map(|d| count_files_recursive(&root.join(d)))
        .sum::<usize>();
    let specs_root = count_spec_dirs(&root.join("specs"));
    let kiro_specs = count_spec_dirs(&root.join(".kiro").join("specs"));
    let mut rules = 0usize;
    for d in [".agent/rules", ".agents/rules", ".cursor/rules"] {
        rules += count_md_files(&root.join(d));
    }
    AntigravityLayoutScan {
        workflows_count: workflows,
        specs_root_count: specs_root,
        kiro_specs_count: kiro_specs,
        rules_count: rules,
        has_state: root.join(".hades").join("state.md").is_file(),
    }
}

fn count_files_recursive(dir: &Path) -> usize {
    if !dir.is_dir() {
        return 0;
    }
    fs::read_dir(dir).map(|e| e.flatten().count()).unwrap_or(0)
}

fn count_md_files(dir: &Path) -> usize {
    if !dir.is_dir() {
        return 0;
    }
    fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| {
                    e.path()
                        .extension()
                        .and_then(|x| x.to_str())
                        .map(|x| x == "md" || x == "mdc")
                        .unwrap_or(false)
                })
                .count()
        })
        .unwrap_or(0)
}

fn count_spec_dirs(dir: &Path) -> usize {
    if !dir.is_dir() {
        return 0;
    }
    fs::read_dir(dir)
        .map(|entries| entries.flatten().filter(|e| e.path().is_dir()).count())
        .unwrap_or(0)
}

// ── Unified scan + scaffold ───────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize)]
pub struct WorkspaceScan {
    pub cursor: CursorProjectScan,
    pub steering_count: usize,
    pub steering: Vec<SteeringDoc>,
    pub kiro_hooks_count: usize,
    pub kiro_mcp_count: usize,
    pub antigravity: AntigravityLayoutScan,
}

pub fn scan_workspace(root: &Path) -> Result<WorkspaceScan> {
    let cursor = scan_cursor_project(root)?;
    let steering = load_steering_docs(root);
    let hooks = load_kiro_hooks(root).unwrap_or_default();
    let kiro_mcp = load_mcp_from_path(&root.join(".kiro").join("settings").join("mcp.json"))
        .and_then(|v| v.get("mcpServers").and_then(|m| m.as_object()).map(|o| o.len()))
        .unwrap_or(0);
    Ok(WorkspaceScan {
        cursor,
        steering_count: steering.len(),
        steering,
        kiro_hooks_count: hooks.len(),
        kiro_mcp_count: kiro_mcp,
        antigravity: scan_antigravity_layout(root),
    })
}

// ── Agent run persistence (Antigravity-style `.agent/runs/`) ─────────────────
