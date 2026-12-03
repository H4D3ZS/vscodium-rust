//! AlienVault OTX passive DNS — JSON with a `passive_dns` array of records,
//! each carrying a `hostname`.

use crate::source::Source;
use serde_json::Value;

pub struct AlienVaultOtx;

impl Source for AlienVaultOtx {
    fn name(&self) -> &'static str {
        "alienvault"
    }
    fn request_url(&self, domain: &str) -> String {
        format!("https://otx.alienvault.com/api/v1/indicators/domain/{domain}/passive_dns")
    }
    fn parse(&self, body: &str) -> Vec<String> {
        let Ok(v) = serde_json::from_str::<Value>(body) else {
            return Vec::new();
        };
        v.get("passive_dns")
            .and_then(Value::as_array)
            .map(|rows| {
                rows.iter()
                    .filter_map(|r| r.get("hostname").and_then(Value::as_str))
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_passive_dns_hostnames() {
        let body = r#"{"passive_dns":[{"hostname":"a.example.com"},{"hostname":"b.example.com"}]}"#;
        assert_eq!(
            AlienVaultOtx.parse(body),
            vec!["a.example.com", "b.example.com"]
        );
    }
}
