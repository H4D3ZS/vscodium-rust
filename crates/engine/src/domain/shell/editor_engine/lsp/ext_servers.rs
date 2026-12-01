// Open VSX extension servers: approved, enabled extension language servers feed the same
// `DetectedLsp` list the built-in detector fills, so `LspManager::ensure_client` starts them
// as separate processes through the one existing LSP client. No extension JS runs.

use super::detector::DetectedLsp;
use openvsx::installed::{approved_servers, load_all};
use openvsx::langconfig::LanguageConfig;
use openvsx::registry::Registry;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};

/// User extension cache for Open VSX installs.
pub fn cache_dir() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("vscodium-rust")
        .join("openvsx-extensions")
}

/// Builtin known-server table plus the user's `<cache>/known-servers.json` overrides.
pub fn registry(cache: &Path) -> Registry {
    let user = std::fs::read_to_string(cache.join("known-servers.json"))
        .ok()
        .and_then(|t| Registry::from_json(&t).ok())
        .unwrap_or_default();
    Registry::builtin().merged(user)
}

pub fn which(name: &str) -> Option<PathBuf> {
    core_kit::runtime_env::which(name).ok()
}

static CONFIGS: OnceLock<RwLock<HashMap<String, LanguageConfig>>> = OnceLock::new();

fn configs() -> &'static RwLock<HashMap<String, LanguageConfig>> {
    CONFIGS.get_or_init(Default::default)
}

/// Language configuration contributed by an installed extension (comments, brackets,
/// auto-closing pairs), if any.
pub fn language_config(language: &str) -> Option<LanguageConfig> {
    configs()
        .read()
        .ok()?
        .get(&language.to_lowercase())
        .cloned()
}

/// What the extension cache provides: launchable servers (enabled AND user-approved
/// for the exact current command, one per language id) and the language configs of
/// enabled extensions. Pure: touches no global state.
pub struct ExtensionLanguages {
    pub servers: Vec<DetectedLsp>,
    pub configs: HashMap<String, LanguageConfig>,
}

pub fn load_extension_languages(cache: &Path) -> ExtensionLanguages {
    let loaded = load_all(cache, &registry(cache), &which);
    let mut configs = HashMap::new();
    for l in loaded.iter().filter(|l| l.entry.enabled) {
        for (lang, cfg) in &l.language_configs {
            configs.insert(lang.to_lowercase(), cfg.clone());
        }
    }
    let servers = approved_servers(&loaded)
        .into_iter()
        .map(|(language, s)| DetectedLsp {
            language: language.to_lowercase(),
            command: s.command,
            args: s.args,
        })
        .collect();
    ExtensionLanguages { servers, configs }
}

/// Re-read the cache, install its language configs process-wide, return its servers.
pub fn extension_servers(cache: &Path) -> Vec<DetectedLsp> {
    let ExtensionLanguages {
        servers,
        configs: loaded,
    } = load_extension_languages(cache);
    if let Ok(mut map) = configs().write() {
        *map = loaded;
    }
    servers
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_approved_enabled_servers_launch_and_language_config_loads() {
        let cache = tempfile::tempdir().unwrap();
        let dir = cache.path().join("acme.fake-1-universal");
        std::fs::create_dir_all(dir.join("server")).unwrap();
        std::fs::write(
            dir.join("package.json"),
            r#"{"name":"fake","publisher":"acme","contributes":{"languages":[{"id":"fakelang","configuration":"lc.json"}]}}"#,
        )
        .unwrap();
        std::fs::write(dir.join("lc.json"), r#"{"comments":{"lineComment":"%%"}}"#).unwrap();
        let exe = dir.join("server/fake");
        std::fs::write(&exe, [0xcf, 0xfa, 0xed, 0xfe]).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        // User override table: points the extension at its bundled binary.
        std::fs::write(
            cache.path().join("known-servers.json"),
            r#"{"acme.fake":{"bundled":["server/fake"]}}"#,
        )
        .unwrap();
        let entry = |approved: Option<&str>, enabled: bool| {
            let e = openvsx::store::Entry {
                id: "acme.fake".into(),
                publisher: "acme".into(),
                version: "1".into(),
                platform: "universal".into(),
                dir: "acme.fake-1-universal".into(),
                sha256: "0".into(),
                enabled,
                approved: approved.map(Into::into),
            };
            let mut s = openvsx::store::Store::default();
            s.extensions.insert(e.id.clone(), e);
            s.save(cache.path()).unwrap();
        };
        entry(None, true);
        // Uses the pure loader: other tests reload the process-wide config table in parallel.
        let l = load_extension_languages(cache.path());
        assert!(l.servers.is_empty(), "unapproved must not launch");
        assert_eq!(l.configs["fakelang"].line_comment.as_deref(), Some("%%"));

        let cmd = exe.canonicalize().unwrap().to_string_lossy().into_owned();
        entry(Some(&cmd), true);
        let s = load_extension_languages(cache.path()).servers;
        assert_eq!(
            (s[0].language.as_str(), s[0].command.as_str()),
            ("fakelang", cmd.as_str())
        );
        entry(Some(&cmd), false);
        let l = load_extension_languages(cache.path());
        assert!(l.servers.is_empty(), "disabled must not launch");
        assert!(
            !l.configs.contains_key("fakelang"),
            "disabled extension contributes no config"
        );
    }
}
