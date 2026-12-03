//! The Internet Archive CDX API — one captured URL per line. The host is
//! extracted centrally by `dedup::normalize`, so the raw lines pass through.

use crate::source::Source;

pub struct Wayback;

impl Source for Wayback {
    fn name(&self) -> &'static str {
        "wayback"
    }
    fn request_url(&self, domain: &str) -> String {
        format!(
            "http://web.archive.org/cdx/search/cdx?url=*.{domain}/*\
             &output=text&fl=original&collapse=urlkey"
        )
    }
    fn parse(&self, body: &str) -> Vec<String> {
        body.lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_string)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passes_raw_urls_through_for_central_host_extraction() {
        let got = Wayback.parse("http://a.example.com/x\nhttps://b.example.com/y\n");
        assert_eq!(
            got,
            vec!["http://a.example.com/x", "https://b.example.com/y"]
        );
    }
}
