//! Provider templates and per-model capabilities.
//!
//! Ported from upstream's data-driven provider config
//! (`config/provider/zcode-builtin.json`, `packages/provider/src/config/
//! model-config.ts`). The shell used to hard-code one `Option<String>` per
//! provider and nothing about what a model can actually do; this gives it the
//! same catalog upstream ships:
//!
//!   * **provider templates** — display name, access type, API dialect, base
//!     URL, the model ids the provider ships with, and where to get a key;
//!   * **model rules** — context window, modality support, tool-call support
//!     and option limits, resolved per model id.
//!
//! Resolution follows upstream exactly, because getting it wrong means a model
//! is advertised with the wrong context window and turns fail at the edge:
//! every rule whose `modelMatch` regex matches (anchored, case-insensitive) is
//! **overlaid in file order**, objects merging recursively so a later rule can
//! set `inputFormat.supportsImage` without dropping `supportsText`.
//!
//! The JSON is embedded at build time. A newer revision can be dropped in at
//! `<config_dir>/provider-builtin.json` without a rebuild; the embedded copy is
//! the fallback, and a malformed override is ignored rather than fatal.

use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;

use regex::Regex;
use serde::Serialize;
use serde_json::{json, Value};

const EMBEDDED: &str = include_str!("../../../resources/provider-builtin.json");

/// How a provider is authenticated — upstream's `access.type`, kept as a string
/// because the set grows with every vendor and the UI only displays it.
#[derive(Clone, Debug, Serialize)]
pub struct ProviderTemplate {
    pub template_id: String,
    pub name: String,
    /// e.g. `api-key`, `zhipu-account`, `zhipu-coding-plan-api-key`.
    pub access_type: String,
    /// Where to manage keys, when the provider publishes a console URL.
    pub api_key_url: Option<String>,
    /// Wire dialect: `openai-chat-completions`, `anthropic-messages`, …
    pub api_type: String,
    pub base_url: Option<String>,
    /// Models the provider ships with, in upstream's order.
    pub builtin_model_ids: Vec<String>,
    /// Logo key for the UI, when one is declared.
    pub logo: Option<String>,
}

/// Resolved capabilities for one model.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct ModelCapabilities {
    pub enabled: bool,
    pub context_window: Option<u64>,
    pub max_output_tokens: Option<u64>,
    pub supports_text_input: bool,
    pub supports_image: bool,
    pub supports_video: bool,
    pub supports_audio: bool,
    pub supports_pdf: bool,
    pub supports_tool_call: bool,
    pub supports_json_schema_output: bool,
    pub supports_native_web_search: bool,
    /// Reasoning levels the model accepts, when it exposes the option.
    pub reasoning_levels: Vec<String>,
}

struct ModelRule {
    model_match: Regex,
    api_type_match: Option<Regex>,
    base_url_match: Option<Regex>,
    config: Value,
}

pub struct Catalog {
    templates: Vec<ProviderTemplate>,
    rules: Vec<ModelRule>,
    /// `revision` from the file, so the UI can show which catalog is loaded.
    pub revision: u64,
}

/// Process-wide catalog, built once from the override file or the embedded copy.
pub fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| Catalog::load(None))
}

/// Build from an explicit override directory. Used by the shells at startup
/// before anything reads [`catalog`], and by tests.
pub fn init_from(config_dir: &Path) -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| Catalog::load(Some(config_dir)))
}

impl Catalog {
    fn load(config_dir: Option<&Path>) -> Self {
        let override_text = config_dir
            .map(|d| d.join("provider-builtin.json"))
            .filter(|p| p.exists())
            .and_then(|p| std::fs::read_to_string(p).ok());

        // A broken override must not take the model picker down with it.
        override_text
            .as_deref()
            .and_then(|t| Self::parse(t).ok())
            .unwrap_or_else(|| {
                Self::parse(EMBEDDED).expect("embedded provider catalog is valid JSON")
            })
    }

    fn parse(text: &str) -> Result<Self, serde_json::Error> {
        let root: Value = serde_json::from_str(text)?;
        let revision = root.get("revision").and_then(Value::as_u64).unwrap_or(0);
        let config = root.get("config").cloned().unwrap_or_else(|| json!({}));

        let templates = config
            .pointer("/providerConfigRules/templateRules")
            .and_then(Value::as_array)
            .map(|rows| rows.iter().filter_map(template_from).collect())
            .unwrap_or_default();

        let rules = config
            .pointer("/modelConfigRules/modelRules")
            .and_then(Value::as_array)
            .map(|rows| rows.iter().filter_map(rule_from).collect())
            .unwrap_or_default();

        Ok(Self { templates, rules, revision })
    }

    pub fn templates(&self) -> &[ProviderTemplate] {
        &self.templates
    }

    pub fn template(&self, template_id: &str) -> Option<&ProviderTemplate> {
        self.templates.iter().find(|t| t.template_id == template_id)
    }

    /// Every model id any template ships with, de-duplicated, with the
    /// templates that offer it. Lets the UI list known models before a
    /// provider's `/models` endpoint has been reached.
    pub fn known_models(&self) -> HashMap<&str, Vec<&str>> {
        let mut out: HashMap<&str, Vec<&str>> = HashMap::new();
        for t in &self.templates {
            for m in &t.builtin_model_ids {
                out.entry(m.as_str()).or_default().push(&t.template_id);
            }
        }
        out
    }

    /// Merged rule config for one model, as raw JSON. `api_type` and `base_url`
    /// are only needed for rules that constrain them; passing `None` skips
    /// those rules rather than matching them.
    pub fn resolve_raw(&self, model_id: &str, api_type: Option<&str>, base_url: Option<&str>) -> Value {
        let normalized = base_url.and_then(normalize_base_url);
        let mut acc = json!({});
        for rule in &self.rules {
            if !rule.model_match.is_match(model_id) {
                continue;
            }
            if let Some(re) = &rule.api_type_match {
                match api_type {
                    Some(t) if re.is_match(t) => {}
                    _ => continue,
                }
            }
            if let Some(re) = &rule.base_url_match {
                match normalized.as_deref() {
                    Some(u) if re.is_match(u) => {}
                    _ => continue,
                }
            }
            overlay(&mut acc, &rule.config);
        }
        acc
    }

    /// Typed view of [`resolve_raw`] — what the model picker and the context
    /// budgeter actually ask for.
    pub fn capabilities(&self, model_id: &str, api_type: Option<&str>, base_url: Option<&str>) -> ModelCapabilities {
        let v = self.resolve_raw(model_id, api_type, base_url);
        let flag = |ptr: &str| v.pointer(ptr).and_then(Value::as_bool).unwrap_or(false);
        ModelCapabilities {
            enabled: v.get("enabled").and_then(Value::as_bool).unwrap_or(true),
            context_window: v.pointer("/properties/contextWindow").and_then(Value::as_u64),
            max_output_tokens: v.pointer("/optionSpecs/maxOutputTokens/max").and_then(Value::as_u64),
            supports_text_input: v
                .pointer("/properties/inputFormat/supportsText")
                .and_then(Value::as_bool)
                .unwrap_or(true),
            supports_image: flag("/properties/inputFormat/supportsImage"),
            supports_video: flag("/properties/inputFormat/supportsVideo"),
            supports_audio: flag("/properties/inputFormat/supportsAudio"),
            supports_pdf: flag("/properties/inputFormat/supportsPdf"),
            supports_tool_call: v
                .pointer("/properties/supportsToolCall")
                .and_then(Value::as_bool)
                .unwrap_or(true),
            supports_json_schema_output: flag("/properties/supportsJsonSchemaOutput"),
            supports_native_web_search: flag("/properties/supportsNativeWebSearch"),
            reasoning_levels: v
                .pointer("/optionSpecs/reasoningLevel/values")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
                .unwrap_or_default(),
        }
    }
}

/// Memoized `capabilities(model_id, None, None)`.
///
/// Resolution walks every rule's regex, and the model picker asks once per row
/// per frame, so the answer is cached. Keyed by model id alone, which is what
/// a picker row knows; call [`Catalog::capabilities`] directly when the API
/// type or base URL matters.
pub fn capabilities_for(model_id: &str) -> ModelCapabilities {
    static CACHE: OnceLock<std::sync::Mutex<HashMap<String, ModelCapabilities>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| std::sync::Mutex::new(HashMap::new()));
    if let Ok(map) = cache.lock() {
        if let Some(hit) = map.get(model_id) {
            return hit.clone();
        }
    }
    let caps = catalog().capabilities(model_id, None, None);
    if let Ok(mut map) = cache.lock() {
        map.insert(model_id.to_string(), caps.clone());
    }
    caps
}

/// "1M" / "200k" / "8192" — a context window short enough for a chip.
pub fn format_context_window(tokens: u64) -> String {
    if tokens >= 1_000_000 && tokens % 1_000_000 == 0 {
        format!("{}M", tokens / 1_000_000)
    } else if tokens >= 1_000 && tokens % 1_000 == 0 {
        format!("{}k", tokens / 1_000)
    } else {
        tokens.to_string()
    }
}

fn template_from(row: &Value) -> Option<ProviderTemplate> {
    let template_id = row.get("templateId")?.as_str()?.to_string();
    let cfg = row.get("config")?;
    // Upstream keeps a per-locale name map; this shell is English-only, so
    // prefer en-US and fall back to whatever is there rather than showing an id.
    let name = row
        .pointer("/templateNameMap/en-US")
        .and_then(Value::as_str)
        .or_else(|| {
            row.get("templateNameMap")
                .and_then(Value::as_object)
                .and_then(|m| m.values().find_map(Value::as_str))
        })
        .unwrap_or(&template_id)
        .to_string();

    Some(ProviderTemplate {
        template_id,
        name,
        access_type: cfg
            .pointer("/access/type")
            .and_then(Value::as_str)
            .unwrap_or("api-key")
            .to_string(),
        api_key_url: cfg
            .pointer("/access/apiKeyManagementUrl")
            .and_then(Value::as_str)
            .map(String::from),
        api_type: cfg
            .pointer("/api/type")
            .and_then(Value::as_str)
            .unwrap_or("openai-chat-completions")
            .to_string(),
        base_url: cfg.pointer("/api/baseUrl").and_then(Value::as_str).map(String::from),
        builtin_model_ids: cfg
            .get("builtinModelIds")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
            .unwrap_or_default(),
        logo: cfg.pointer("/logo/key").and_then(Value::as_str).map(String::from),
    })
}

fn rule_from(row: &Value) -> Option<ModelRule> {
    let pattern = row.get("modelMatch")?.as_str()?;
    Some(ModelRule {
        model_match: anchored(pattern)?,
        api_type_match: row.get("apiTypeMatch").and_then(Value::as_str).and_then(anchored),
        base_url_match: row.get("baseUrlMatch").and_then(Value::as_str).and_then(anchored),
        config: row.get("config").cloned().unwrap_or_else(|| json!({})),
    })
}

/// Upstream matches with `new RegExp("^(?:" + pattern + ")$", "i")`. A pattern
/// the Rust engine cannot compile is dropped rather than failing the load —
/// one unusable rule must not cost the whole catalog.
fn anchored(pattern: &str) -> Option<Regex> {
    Regex::new(&format!("(?i)^(?:{pattern})$")).ok()
}

/// Host casing, the default port and a trailing slash must not change which
/// rule matches. Query and fragment keep their casing, as upstream does.
fn normalize_base_url(value: &str) -> Option<String> {
    let (scheme, rest) = value.split_once("://")?;
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    let (path, suffix) = match path.find(['?', '#']) {
        Some(i) => (&path[..i], &path[i..]),
        None => (path, ""),
    };
    let mut authority = authority.to_lowercase();
    for default in [":80", ":443"] {
        if authority.ends_with(default) {
            authority.truncate(authority.len() - default.len());
        }
    }
    let path = path.trim_end_matches('/');
    Some(format!("{}://{}{}{}", scheme.to_lowercase(), authority, path, suffix))
}

/// Recursive merge: objects deep-merge, everything else replaces. This is what
/// lets a narrow rule tweak one capability flag without resetting its siblings.
fn overlay(target: &mut Value, patch: &Value) {
    match (target, patch) {
        (Value::Object(t), Value::Object(p)) => {
            for (k, v) in p {
                match t.get_mut(k) {
                    Some(existing) if existing.is_object() && v.is_object() => overlay(existing, v),
                    _ => {
                        t.insert(k.clone(), v.clone());
                    }
                }
            }
        }
        (t, p) => *t = p.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cat() -> Catalog {
        Catalog::parse(EMBEDDED).expect("embedded catalog parses")
    }

    #[test]
    fn embedded_catalog_has_templates_and_rules() {
        let c = cat();
        assert!(c.revision > 0);
        assert!(c.templates().len() >= 20, "got {}", c.templates().len());
        assert!(c.rules.len() >= 50, "got {}", c.rules.len());

        // A template every install needs: the local sovereign endpoint.
        let local = c
            .templates()
            .iter()
            .find(|t| t.template_id.contains("lemonade") || t.template_id.contains("sovereign"))
            .expect("a local/sovereign template");
        assert!(!local.api_type.is_empty());
    }

    #[test]
    fn unknown_model_falls_back_to_the_baseline_rule() {
        let caps = cat().capabilities("something-nobody-ships", None, None);
        // The `.*` rule is the floor for anything unrecognised.
        assert_eq!(caps.context_window, Some(200_000));
        assert!(caps.supports_tool_call);
        assert!(caps.supports_text_input);
        assert!(!caps.supports_image);
        assert!(caps.enabled);
    }

    #[test]
    fn later_rules_overlay_earlier_ones() {
        let c = cat();
        // Three rules match "glm-5.3" — the `.*` baseline (200k), the glm-5
        // family (200k) and glm-5.3 itself (1M). File order decides, so the
        // most specific one, which comes last, wins.
        let caps = c.capabilities("glm-5.3", None, None);
        assert_eq!(caps.context_window, Some(1_000_000));
        // Flags it never mentions still come from the baseline.
        assert!(caps.supports_tool_call);
        assert!(caps.supports_text_input);

        // The broader family rule alone gives the family window.
        assert_eq!(c.capabilities("glm-5", None, None).context_window, Some(200_000));
    }

    #[test]
    fn nested_objects_merge_rather_than_replace() {
        // glm-5 sets inputFormat.supportsImage/Video only; supportsText comes
        // from the baseline and must not be lost.
        let raw = cat().resolve_raw("glm-5", None, None);
        let input = raw.pointer("/properties/inputFormat").expect("inputFormat");
        assert_eq!(input.get("supportsText"), Some(&json!(true)));
        assert_eq!(input.get("supportsImage"), Some(&json!(false)));
    }

    #[test]
    fn matching_is_case_insensitive_and_anchored() {
        let c = cat();
        // Upstream matches case-insensitively, so the picker's casing cannot
        // change a model's advertised limits.
        assert_eq!(
            c.capabilities("GLM-5.3", None, None).context_window,
            c.capabilities("glm-5.3", None, None).context_window,
        );

        // Anchored on both ends: the pattern has to cover the whole id.
        let re = anchored("glm-5").expect("compiles");
        assert!(re.is_match("glm-5"));
        assert!(re.is_match("GLM-5"));
        assert!(!re.is_match("glm-5-air"));
        assert!(!re.is_match("xglm-5"));

        // An uncompilable pattern is dropped, not fatal.
        assert!(anchored("(?<bad").is_none());
    }

    #[test]
    fn context_window_formats_short() {
        assert_eq!(format_context_window(1_000_000), "1M");
        assert_eq!(format_context_window(200_000), "200k");
        assert_eq!(format_context_window(8_192), "8192");
    }

    #[test]
    fn known_models_maps_ids_to_templates() {
        let c = cat();
        let known = c.known_models();
        assert!(!known.is_empty());
        let (_, templates) = known.iter().next().unwrap();
        assert!(!templates.is_empty());
    }

    #[test]
    fn base_url_normalization_ignores_case_port_and_trailing_slash() {
        assert_eq!(
            normalize_base_url("HTTPS://API.Example.com:443/v1/"),
            Some("https://api.example.com/v1".to_string())
        );
        assert_eq!(
            normalize_base_url("http://127.0.0.1:13305/v1"),
            Some("http://127.0.0.1:13305/v1".to_string())
        );
        assert_eq!(normalize_base_url("not a url"), None);
    }
}
