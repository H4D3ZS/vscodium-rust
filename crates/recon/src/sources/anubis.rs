//! Anubis (jldc.me) — a flat JSON array of subdomain strings.

use crate::source::Source;

pub struct Anubis;

impl Source for Anubis {
    fn name(&self) -> &'static str {
        "anubis"
    }
    fn request_url(&self, domain: &str) -> String {
        format!("https://jldc.me/anubis/subdomains/{domain}")
    }
    fn parse(&self, body: &str) -> Vec<String> {
        serde_json::from_str::<Vec<String>>(body).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_json_string_array() {
        assert_eq!(
            Anubis.parse(r#"["a.example.com","b.example.com"]"#),
            vec!["a.example.com", "b.example.com"]
        );
        assert!(Anubis.parse("not json").is_empty());
    }
}
