//! Load nuclei templates from YAML — a single string or a directory tree.
//! Parse failures are skipped (and counted), never fatal, so pointing the
//! loader at the full community corpus (thousands of files, some using features
//! this engine does not model yet) still yields every template it can run.

use crate::template::Template;
use std::path::Path;
use walkdir::WalkDir;

/// Hard cap on templates loaded from a directory (bounded memory).
pub const MAX_TEMPLATES: usize = 20_000;

/// Parse one template from YAML text.
pub fn parse_template(yaml: &str) -> Result<Template, String> {
    serde_yaml_ng::from_str(yaml).map_err(|e| e.to_string())
}

/// The outcome of loading a directory: the HTTP templates that parsed, plus how
/// many `.yaml`/`.yml` files were seen and how many were skipped.
#[derive(Debug, Default)]
pub struct Loaded {
    pub templates: Vec<Template>,
    pub seen: usize,
    pub skipped: usize,
}

/// Recursively load every `.yaml`/`.yml` HTTP template under `dir`. Non-YAML,
/// non-HTTP, and unparseable files are skipped. An optional `tag_filter`
/// substring keeps only templates whose `tags` contain it.
pub fn load_dir(dir: &Path, tag_filter: Option<&str>) -> Loaded {
    let mut out = Loaded::default();
    for entry in WalkDir::new(dir).into_iter().filter_map(Result::ok) {
        if out.templates.len() >= MAX_TEMPLATES {
            break;
        }
        let path = entry.path();
        if !is_yaml(path) {
            continue;
        }
        out.seen += 1;
        let Ok(text) = std::fs::read_to_string(path) else {
            out.skipped += 1;
            continue;
        };
        match parse_template(&text) {
            Ok(t) if t.http.is_empty() => out.skipped += 1, // not an HTTP template
            Ok(t) if tag_filter.is_some_and(|f| !t.info.tags.contains(f)) => {} // filtered out
            Ok(t) => out.templates.push(t),
            Err(_) => out.skipped += 1,
        }
    }
    out
}

fn is_yaml(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|e| e.to_str()),
        Some("yaml") | Some("yml")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_yaml_with_list_tags_and_http() {
        let yaml = r#"
id: test-tpl
info:
  name: Test
  severity: medium
  tags:
    - cve
    - rce
http:
  - method: GET
    path:
      - "{{BaseURL}}/x"
    matchers:
      - type: status
        status: [200]
"#;
        let t = parse_template(yaml).unwrap();
        assert_eq!(t.id, "test-tpl");
        assert_eq!(t.info.tags, "cve,rce"); // YAML list folded to a comma string
        assert_eq!(t.http.len(), 1);
        assert_eq!(t.http[0].matchers[0].status, vec![200]);
    }

    #[test]
    fn non_http_template_parses_empty_and_garbage_errors() {
        // A DNS template parses but has no http block.
        let dns = parse_template("id: d\ninfo:\n  name: D\ndns:\n  - name: x").unwrap();
        assert!(dns.http.is_empty());
        // Invalid YAML is an error, not a panic.
        assert!(parse_template(": : not yaml : :").is_err());
    }
}
