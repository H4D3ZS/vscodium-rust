//! crt.sh — certificate transparency logs. Returns a JSON array whose
//! `name_value` / `common_name` fields may each hold several newline-separated
//! names (and leading `*.` wildcards).

use crate::source::Source;
use serde_json::Value;

pub struct CrtSh;

impl Source for CrtSh {
    fn name(&self) -> &'static str {
        "crtsh"
    }
    fn request_url(&self, domain: &str) -> String {
        format!("https://crt.sh/?q=%25.{domain}&output=json")
    }
    fn parse(&self, body: &str) -> Vec<String> {
        let Ok(Value::Array(rows)) = serde_json::from_str::<Value>(body) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for row in &rows {
            for key in ["name_value", "common_name"] {
                if let Some(s) = row.get(key).and_then(Value::as_str) {
                    out.extend(
                        s.split(['\n', '\t', ' '])
                            .filter(|p| !p.is_empty())
                            .map(str::to_string),
                    );
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_name_value_with_multiple_names() {
        let body = r#"[{"name_value":"a.example.com\n*.b.example.com","common_name":"c.example.com"},{"name_value":"d.example.com"}]"#;
        let got = CrtSh.parse(body);
        assert!(got.contains(&"a.example.com".to_string()));
        assert!(got.contains(&"*.b.example.com".to_string()));
        assert!(got.contains(&"c.example.com".to_string()));
        assert!(got.contains(&"d.example.com".to_string()));
    }

    #[test]
    fn invalid_json_is_empty_not_a_panic() {
        assert!(CrtSh.parse("<html>rate limited</html>").is_empty());
    }
}
