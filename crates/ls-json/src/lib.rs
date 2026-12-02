//! JSON / JSONC front end for the shared schema-engine language server.

use schema_engine::assoc::UserSchema;
use schema_engine::complete::Syntax;
use schema_engine::format_json::{format, FormatOptions};
use schema_engine::json_parser::{parse, Options};
use schema_engine::lsp::{Config, Language, Parsed};
use serde_json::Value;

pub struct JsonLanguage;

/// Files VS Code treats as JSON with comments and trailing commas.
fn is_jsonc(path: &str) -> bool {
    let p = path.replace('\\', "/").to_ascii_lowercase();
    let name = p.rsplit('/').next().unwrap_or("");
    p.ends_with(".jsonc")
        || p.ends_with(".json5")
        || p.ends_with(".code-workspace")
        || name.starts_with("tsconfig")
        || name.starts_with("jsconfig")
        || name.starts_with(".eslintrc")
        || name == ".babelrc"
        || name == "devcontainer.json"
        || name == ".devcontainer.json"
        || (p.contains("/.vscode/") && p.ends_with(".json"))
}

impl Language for JsonLanguage {
    fn name(&self) -> &'static str {
        "json"
    }

    fn syntax(&self) -> Syntax {
        Syntax::Json
    }

    fn trigger_characters(&self) -> Vec<String> {
        vec!["\"".into(), ":".into()]
    }

    fn parse(&self, text: &str, path: &str) -> Parsed {
        let opts = if is_jsonc(path) { Options::JSONC } else { Options::JSON };
        let p = parse(text, opts);
        Parsed { roots: p.root.into_iter().collect(), errors: p.errors, comments: p.comments, ..Parsed::default() }
    }

    fn format(&self, text: &str, parsed: &Parsed, tab_size: usize, insert_spaces: bool) -> Option<String> {
        parsed.errors.is_empty().then(|| format(text, FormatOptions { tab_size, insert_spaces }))
    }

    fn apply_settings(&self, settings: &Value, cfg: &mut Config) {
        let section = settings.get("json").unwrap_or(settings);
        cfg.apply_section(section);
        if let Some(s) = section.get("schemas") {
            cfg.schemas = UserSchema::list_from_json(s);
        }
    }
}
