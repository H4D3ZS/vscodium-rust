//! Settings portability — export and import the shell's configuration.
//!
//! Upstream syncs settings through an account. This is the local-first
//! equivalent: one signed-nothing, plain-JSON bundle you move yourself, which
//! works offline, between machines that never talk to each other, and into a
//! dotfiles repo.
//!
//! What travels: editor preferences, keybindings, agent profiles, project rules
//! and the MCP server list. What never travels: API keys and tokens. A bundle
//! is meant to be committable, so anything secret is excluded by construction
//! rather than by the user remembering to scrub it.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Files that make up a bundle, relative to the config directory.
///
/// Adding a file here makes it portable; the exclusion list below is what
/// keeps credentials out.
const INCLUDED: &[&str] = &[
    "settings.json",
    "keybindings.json",
    "agents.json",
    "rules.json",
    "mcp_servers.json",
];

/// Never exported, even if someone adds them to `INCLUDED` by accident.
const EXCLUDED: &[&str] = &["api_keys.json", "auth.json", "session.json", "chats.json"];

pub const BUNDLE_VERSION: u32 = 1;

#[derive(Serialize, Deserialize, Debug, PartialEq)]
pub struct SettingsBundle {
    pub version: u32,
    /// What produced it, for a human reading the file later.
    #[serde(default)]
    pub produced_by: String,
    /// Relative file name -> parsed JSON contents.
    pub files: std::collections::BTreeMap<String, Value>,
}

/// Collect a bundle from `config_dir`. Missing files are skipped, not an error:
/// a fresh install has no keybindings file and that is fine.
pub fn export(config_dir: &Path, produced_by: &str) -> SettingsBundle {
    let mut files = std::collections::BTreeMap::new();
    for name in INCLUDED {
        if EXCLUDED.contains(name) {
            continue;
        }
        let path = config_dir.join(name);
        if let Some(value) = std::fs::read_to_string(&path)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        {
            files.insert((*name).to_string(), value);
        }
    }
    SettingsBundle {
        version: BUNDLE_VERSION,
        produced_by: produced_by.to_string(),
        files,
    }
}

pub fn write(config_dir: &Path, dest: &Path, produced_by: &str) -> Result<usize, String> {
    let bundle = export(config_dir, produced_by);
    let count = bundle.files.len();
    let json = serde_json::to_string_pretty(&bundle).map_err(|e| e.to_string())?;
    std::fs::write(dest, json).map_err(|e| e.to_string())?;
    Ok(count)
}

/// Apply a bundle into `config_dir`, returning the files written.
///
/// Each replaced file is kept as `<name>.bak` first: an import that silently
/// destroyed a working configuration would be unforgivable, and "undo" has to
/// mean something without a VCS in the config directory.
pub fn import(config_dir: &Path, bundle: &SettingsBundle) -> Result<Vec<String>, String> {
    if bundle.version > BUNDLE_VERSION {
        return Err(format!(
            "This bundle is version {} and this build understands {BUNDLE_VERSION}. Update first.",
            bundle.version
        ));
    }
    std::fs::create_dir_all(config_dir).map_err(|e| e.to_string())?;

    let mut written = Vec::new();
    for (name, value) in &bundle.files {
        // A bundle is a file from elsewhere: never let it name a path outside
        // the config directory.
        if !is_safe_name(name) || EXCLUDED.contains(&name.as_str()) {
            continue;
        }
        let path = config_dir.join(name);
        if path.exists() {
            let _ = std::fs::copy(&path, path.with_extension("json.bak"));
        }
        let json = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
        std::fs::write(&path, json).map_err(|e| format!("{name}: {e}"))?;
        written.push(name.clone());
    }
    Ok(written)
}

pub fn read(src: &Path) -> Result<SettingsBundle, String> {
    let text = std::fs::read_to_string(src).map_err(|e| e.to_string())?;
    serde_json::from_str(&text).map_err(|e| format!("Not a settings bundle: {e}"))
}

/// A plain file name, no directories and no traversal.
fn is_safe_name(name: &str) -> bool {
    !name.is_empty()
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains("..")
        && Path::new(name).file_name().map(|f| f == name).unwrap_or(false)
}

/// Default place to write a bundle.
pub fn default_bundle_path() -> PathBuf {
    dirs::download_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("vscodium-rust-settings.json")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn scratch(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("bundle-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn export_takes_settings_and_leaves_credentials_behind() {
        let dir = scratch("export");
        std::fs::write(dir.join("settings.json"), r#"{"tab_size":4}"#).unwrap();
        std::fs::write(dir.join("agents.json"), r#"{"profiles":[]}"#).unwrap();
        // Secrets live in the same directory and must not travel.
        std::fs::write(dir.join("api_keys.json"), r#"{"openai":"sk-live"}"#).unwrap();
        std::fs::write(dir.join("chats.json"), r#"{"threads":[]}"#).unwrap();

        let bundle = export(&dir, "test");
        assert!(bundle.files.contains_key("settings.json"));
        assert!(bundle.files.contains_key("agents.json"));
        assert!(!bundle.files.contains_key("api_keys.json"));
        assert!(!bundle.files.contains_key("chats.json"));

        // And nothing resembling the key is anywhere in the serialized form.
        let text = serde_json::to_string(&bundle).unwrap();
        assert!(!text.contains("sk-live"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn import_writes_files_and_backs_up_what_it_replaces() {
        let dir = scratch("import");
        std::fs::write(dir.join("settings.json"), r#"{"tab_size":2}"#).unwrap();

        let mut files = std::collections::BTreeMap::new();
        files.insert("settings.json".to_string(), json!({ "tab_size": 8 }));
        files.insert("keybindings.json".to_string(), json!([{ "key": "ctrl+k" }]));
        let bundle = SettingsBundle { version: 1, produced_by: "t".into(), files };

        let written = import(&dir, &bundle).unwrap();
        assert_eq!(written, vec!["keybindings.json", "settings.json"]);
        let now: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("settings.json")).unwrap()).unwrap();
        assert_eq!(now["tab_size"], json!(8));
        // The previous settings are recoverable.
        let backup: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("settings.json.bak")).unwrap())
                .unwrap();
        assert_eq!(backup["tab_size"], json!(2));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn import_refuses_escaping_names_and_newer_versions() {
        let dir = scratch("evil");
        let mut files = std::collections::BTreeMap::new();
        files.insert("../../.ssh/authorized_keys".to_string(), json!("pwned"));
        files.insert("sub/dir.json".to_string(), json!(1));
        files.insert("api_keys.json".to_string(), json!({ "openai": "sk" }));
        files.insert("settings.json".to_string(), json!({ "ok": true }));
        let bundle = SettingsBundle { version: 1, produced_by: "t".into(), files };

        let written = import(&dir, &bundle).unwrap();
        // Only the legitimate name was written.
        assert_eq!(written, vec!["settings.json"]);
        assert!(!dir.join("sub").exists());
        assert!(!dir.join("api_keys.json").exists());

        // A bundle from a newer build is refused rather than half-applied.
        let newer = SettingsBundle {
            version: BUNDLE_VERSION + 1,
            produced_by: "t".into(),
            files: Default::default(),
        };
        assert!(import(&dir, &newer).is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn round_trip_through_a_file() {
        let dir = scratch("rt");
        std::fs::write(dir.join("settings.json"), r#"{"theme":"Obsidian"}"#).unwrap();
        let dest = dir.join("bundle.json");

        assert_eq!(write(&dir, &dest, "vscodium-rust/test").unwrap(), 1);
        let loaded = read(&dest).unwrap();
        assert_eq!(loaded.version, BUNDLE_VERSION);
        assert_eq!(loaded.files["settings.json"]["theme"], json!("Obsidian"));

        // Garbage is reported, not silently treated as empty.
        std::fs::write(&dest, "nonsense").unwrap();
        assert!(read(&dest).is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
