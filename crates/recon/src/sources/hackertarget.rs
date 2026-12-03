//! HackerTarget hostsearch — plain-text `host,ip` lines. The free endpoint is
//! rate-limited; when exhausted it returns an `API count exceeded` message,
//! which we treat as no results rather than as a host.

use crate::source::Source;

pub struct HackerTarget;

impl Source for HackerTarget {
    fn name(&self) -> &'static str {
        "hackertarget"
    }
    fn request_url(&self, domain: &str) -> String {
        format!("https://api.hackertarget.com/hostsearch/?q={domain}")
    }
    fn parse(&self, body: &str) -> Vec<String> {
        if body.contains("API count exceeded") || body.starts_with("error") {
            return Vec::new();
        }
        body.lines()
            .filter_map(|line| line.split(',').next())
            .filter(|h| !h.is_empty())
            .map(str::to_string)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_host_column_and_handles_quota_message() {
        let got = HackerTarget.parse("a.example.com,1.2.3.4\nb.example.com,5.6.7.8");
        assert_eq!(got, vec!["a.example.com", "b.example.com"]);
        assert!(HackerTarget
            .parse("API count exceeded - Enterprise Grade Runtime")
            .is_empty());
    }
}
