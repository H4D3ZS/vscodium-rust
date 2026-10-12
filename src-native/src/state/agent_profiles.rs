//! Named agent profiles.
//!
//! Ported from upstream's bots: a saved identity that carries its own model,
//! mode, sampling settings, approval policy and extra system prompt, so
//! "careful reviewer on the big model" and "fast local refactorer" are one
//! click apart instead of six settings to re-set by hand.
//!
//! Stored next to the conversation history in `~/.vscodium-rust/agents.json`.
//! Loading is tolerant: an unknown or truncated file yields the built-in
//! defaults rather than an error, because a broken profile must never stop the
//! shell from starting.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct AgentProfile {
    pub name: String,
    /// Empty means "whatever is currently selected".
    #[serde(default)]
    pub model: String,
    /// `Agent`, `Ask`, `Chat` — the shell's own mode strings.
    #[serde(default = "default_mode")]
    pub mode: String,
    #[serde(default = "default_temperature")]
    pub temperature: f32,
    #[serde(default = "default_effort")]
    pub reasoning_effort: String,
    /// Run tools without prompting. Off by default: a profile that silently
    /// enables it would be a nasty surprise.
    #[serde(default)]
    pub auto_approve: bool,
    /// Appended to the system prompt when this profile is active.
    #[serde(default)]
    pub instructions: String,
    /// Built-ins cannot be deleted, only copied.
    #[serde(default)]
    pub builtin: bool,
}

fn default_mode() -> String {
    "Agent".to_string()
}

fn default_temperature() -> f32 {
    0.3
}

fn default_effort() -> String {
    "medium".to_string()
}

impl Default for AgentProfile {
    fn default() -> Self {
        Self {
            name: "Custom".into(),
            model: String::new(),
            mode: default_mode(),
            temperature: default_temperature(),
            reasoning_effort: default_effort(),
            auto_approve: false,
            instructions: String::new(),
            builtin: false,
        }
    }
}

/// The profiles every install starts with. They describe working styles, not
/// vendors, so they stay valid whatever model is loaded.
pub fn builtins() -> Vec<AgentProfile> {
    vec![
        AgentProfile {
            name: "Builder".into(),
            mode: "Agent".into(),
            temperature: 0.3,
            reasoning_effort: "medium".into(),
            auto_approve: false,
            instructions: "Make the change, run the checks, report what you verified.".into(),
            builtin: true,
            ..Default::default()
        },
        AgentProfile {
            name: "Reviewer".into(),
            mode: "Ask".into(),
            temperature: 0.1,
            reasoning_effort: "high".into(),
            auto_approve: false,
            instructions: "Review only. Name concrete defects with file and line; do not edit."
                .into(),
            builtin: true,
            ..Default::default()
        },
        AgentProfile {
            name: "Explainer".into(),
            mode: "Chat".into(),
            temperature: 0.5,
            reasoning_effort: "low".into(),
            auto_approve: false,
            instructions: "Explain the code that is there. Short, concrete, no restructuring advice."
                .into(),
            builtin: true,
            ..Default::default()
        },
        AgentProfile {
            name: "Autopilot".into(),
            mode: "Agent".into(),
            temperature: 0.4,
            reasoning_effort: "high".into(),
            // The one profile where tools run unattended — it exists for long
            // unattended runs, and the name says so.
            auto_approve: true,
            instructions: "Work the task end to end without stopping to ask; leave a summary."
                .into(),
            builtin: true,
            ..Default::default()
        },
    ]
}

#[derive(Serialize, Deserialize, Default)]
struct ProfileFile {
    #[serde(default)]
    profiles: Vec<AgentProfile>,
}

pub fn profiles_path(session_dir: Option<&Path>) -> PathBuf {
    let dir = session_dir
        .map(|d| d.to_path_buf())
        .or_else(|| dirs::home_dir().map(|h| h.join(".vscodium-rust")))
        .unwrap_or_default();
    dir.join("agents.json")
}

/// Built-ins plus whatever the user saved. A user profile with the same name as
/// a built-in replaces it, so a built-in can be tuned without losing the slot.
pub fn load(path: &Path) -> Vec<AgentProfile> {
    let saved: Vec<AgentProfile> = std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str::<ProfileFile>(&t).ok())
        .map(|f| f.profiles)
        .unwrap_or_default();

    let mut out = builtins();
    for profile in saved {
        if let Some(slot) = out.iter_mut().find(|p| p.name == profile.name) {
            *slot = AgentProfile { builtin: slot.builtin, ..profile };
        } else {
            out.push(profile);
        }
    }
    out
}

/// Persist the profiles that differ from the built-ins.
///
/// Built-ins are re-derived on load, so only edits and additions are written —
/// which keeps the file small and lets a future release improve a built-in the
/// user never touched.
pub fn save(path: &Path, profiles: &[AgentProfile]) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let defaults = builtins();
    let keep: Vec<AgentProfile> = profiles
        .iter()
        .filter(|p| !defaults.iter().any(|d| d == *p))
        .cloned()
        .collect();
    if let Ok(json) = serde_json::to_string_pretty(&ProfileFile { profiles: keep }) {
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, path);
        }
    }
}

/// A name that does not collide, by appending " 2", " 3", …
pub fn unique_name(existing: &[AgentProfile], base: &str) -> String {
    let base = if base.trim().is_empty() { "Custom" } else { base.trim() };
    if !existing.iter().any(|p| p.name == base) {
        return base.to_string();
    }
    for n in 2..100 {
        let candidate = format!("{base} {n}");
        if !existing.iter().any(|p| p.name == candidate) {
            return candidate;
        }
    }
    format!("{base} {}", crate::state::chat_store::now_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("agents-{tag}-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&d);
        d
    }

    #[test]
    fn load_without_a_file_gives_the_builtins() {
        let path = tmp_dir("none").join("missing.json");
        let loaded = load(&path);
        assert_eq!(loaded.len(), builtins().len());
        assert!(loaded.iter().all(|p| p.builtin));
        // Only Autopilot ships with unattended tools.
        let auto: Vec<&str> = loaded
            .iter()
            .filter(|p| p.auto_approve)
            .map(|p| p.name.as_str())
            .collect();
        assert_eq!(auto, vec!["Autopilot"]);
    }

    #[test]
    fn a_user_profile_is_added_and_an_edited_builtin_replaces_its_slot() {
        let dir = tmp_dir("rt");
        let path = dir.join("agents.json");

        let mut profiles = builtins();
        // Tune a built-in …
        profiles[1].temperature = 0.9;
        // … and add one of our own.
        profiles.push(AgentProfile {
            name: "Mine".into(),
            model: "local-gguf".into(),
            instructions: "be terse".into(),
            ..Default::default()
        });
        save(&path, &profiles);

        let loaded = load(&path);
        assert_eq!(loaded.len(), builtins().len() + 1);
        let reviewer = loaded.iter().find(|p| p.name == "Reviewer").unwrap();
        assert_eq!(reviewer.temperature, 0.9);
        // It keeps its built-in flag, so it still cannot be deleted.
        assert!(reviewer.builtin);
        let mine = loaded.iter().find(|p| p.name == "Mine").unwrap();
        assert_eq!(mine.model, "local-gguf");
        assert!(!mine.builtin);

        // Untouched built-ins are not written to the file.
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("Explainer"), "{text}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_file_falls_back_to_builtins() {
        let dir = tmp_dir("bad");
        let path = dir.join("agents.json");
        std::fs::write(&path, "}{ not json").unwrap();
        assert_eq!(load(&path).len(), builtins().len());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unique_name_avoids_collisions() {
        let existing = builtins();
        assert_eq!(unique_name(&existing, "Fresh"), "Fresh");
        assert_eq!(unique_name(&existing, "Builder"), "Builder 2");
        assert_eq!(unique_name(&existing, "  "), "Custom");

        let mut two = existing.clone();
        two.push(AgentProfile { name: "Builder 2".into(), ..Default::default() });
        assert_eq!(unique_name(&two, "Builder"), "Builder 3");
    }
}
