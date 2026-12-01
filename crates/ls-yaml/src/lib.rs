//! YAML front end for the shared schema-engine language server.

mod completion;
mod parse;
mod scalar;

use schema_engine::complete::Syntax;
use schema_engine::lsp::{Config, Language, Parsed, View};
use serde_json::Value;

pub use parse::parse as parse_yaml;

pub struct YamlLanguage;

/// `# yaml-language-server: $schema=<uri-or-path>` among the leading comment lines.
pub fn modeline_schema(text: &str) -> Option<String> {
    for line in text.lines().take(30) {
        let t = line.trim();
        if t.is_empty() || t == "---" {
            continue;
        }
        let Some(c) = t.strip_prefix('#') else { break };
        let c = c.trim();
        if let Some(rest) = c.strip_prefix("yaml-language-server:") {
            if let Some(v) = rest.trim().strip_prefix("$schema=") {
                return Some(v.trim().to_string());
            }
        }
    }
    None
}

/// Resolve a relative modeline schema against the document's directory.
fn absolutize(schema: &str, doc_path: &str) -> String {
    if schema.contains("://") || schema.starts_with("urn:") {
        return schema.to_string();
    }
    let p = std::path::Path::new(doc_path);
    let joined = if std::path::Path::new(schema).is_absolute() { std::path::PathBuf::from(schema) } else { p.parent().unwrap_or(p).join(schema) };
    url_from_path(&joined)
}

fn url_from_path(p: &std::path::Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let s = s.strip_prefix('/').unwrap_or(&s);
    format!("file:///{}", s.replace(' ', "%20"))
}

impl Language for YamlLanguage {
    fn name(&self) -> &'static str {
        "yaml"
    }

    fn syntax(&self) -> Syntax {
        Syntax::Yaml
    }

    fn trigger_characters(&self) -> Vec<String> {
        vec![" ".into(), ":".into(), "-".into()]
    }

    fn parse(&self, text: &str, _path: &str) -> Parsed {
        parse::parse(text)
    }

    fn declared_schema(&self, text: &str, path: &str) -> Option<String> {
        modeline_schema(text).map(|s| absolutize(&s, path))
    }

    fn validate_despite_errors(&self) -> bool {
        false
    }

    fn completion_view(&self, text: &str, offset: usize, _path: &str) -> View {
        completion::view(text, offset)
    }

    /// Basic formatting: trailing whitespace, runs of blank lines, final newline.
    /// Block scalars are left alone; indentation is never rewritten.
    fn format(&self, text: &str, parsed: &Parsed, _tab_size: usize, _insert_spaces: bool) -> Option<String> {
        if !parsed.errors.is_empty() {
            return None;
        }
        let mut out = String::with_capacity(text.len());
        let (mut pos, mut blank_run) = (0usize, 0usize);
        for raw in text.split_inclusive('\n') {
            let end = pos + raw.len();
            let protected = parsed.protected.iter().any(|(s, e)| pos < *e && end > *s);
            let body = raw.trim_end_matches(['\n', '\r']);
            if protected {
                out.push_str(raw);
                blank_run = 0;
            } else if body.trim().is_empty() {
                blank_run += 1;
                if blank_run == 1 {
                    out.push('\n');
                }
            } else {
                blank_run = 0;
                out.push_str(body.trim_end());
                out.push('\n');
            }
            pos = end;
        }
        let trimmed = out.trim_end_matches('\n');
        Some(if trimmed.is_empty() { String::new() } else { format!("{trimmed}\n") })
    }

    fn apply_settings(&self, settings: &Value, cfg: &mut Config) {
        let section = settings.get("yaml").unwrap_or(settings);
        cfg.apply_section(section);
        if let Some(s) = section.get("schemas") {
            cfg.apply_yaml_schemas(s);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modeline_is_found_in_leading_comments_only() {
        assert_eq!(modeline_schema("# yaml-language-server: $schema=https://x/y.json\na: 1").as_deref(), Some("https://x/y.json"));
        assert_eq!(modeline_schema("---\n# note\n# yaml-language-server: $schema=./s.json\n").as_deref(), Some("./s.json"));
        assert_eq!(modeline_schema("a: 1\n# yaml-language-server: $schema=late.json\n"), None);
    }

    #[test]
    fn relative_modeline_resolves_next_to_document() {
        assert_eq!(absolutize("./s.json", "/w/app/x.yaml"), "file:///w/app/./s.json");
    }
}
