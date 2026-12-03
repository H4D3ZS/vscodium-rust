//! CertSpotter (SSLMate) issuances — certificate transparency. Keyless access
//! is rate-limited but needs no token; each issuance lists its `dns_names`.

use crate::source::Source;
use serde_json::Value;

pub struct CertSpotter;

impl Source for CertSpotter {
    fn name(&self) -> &'static str {
        "certspotter"
    }
    fn request_url(&self, domain: &str) -> String {
        format!(
            "https://api.certspotter.com/v1/issuances?domain={domain}\
             &include_subdomains=true&expand=dns_names"
        )
    }
    fn accept(&self) -> Option<&'static str> {
        Some("application/json")
    }
    fn parse(&self, body: &str) -> Vec<String> {
        let Ok(Value::Array(rows)) = serde_json::from_str::<Value>(body) else {
            return Vec::new();
        };
        rows.iter()
            .filter_map(|r| r.get("dns_names").and_then(Value::as_array))
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_dns_names_arrays() {
        let body =
            r#"[{"dns_names":["a.example.com","*.example.com"]},{"dns_names":["b.example.com"]}]"#;
        let got = CertSpotter.parse(body);
        assert_eq!(got, vec!["a.example.com", "*.example.com", "b.example.com"]);
    }
}
