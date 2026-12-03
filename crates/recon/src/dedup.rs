//! Normalize and filter raw source output down to real, unique subdomains of
//! the target apex. Pure and offline.

/// Keep only valid hostnames that are the apex itself or a subdomain of it,
/// preserving input order (the caller dedups).
pub fn keep_in_domain(candidates: Vec<String>, domain: &str) -> Vec<String> {
    let suffix = format!(".{domain}");
    candidates
        .into_iter()
        .filter_map(|h| normalize(&h))
        .filter(|h| h.as_str() == domain || h.ends_with(&suffix))
        .collect()
}

/// Lowercase and strip scheme, userinfo, port, path, a leading `*.`/dot and a
/// trailing dot, then validate RFC-1123 label shape. Returns `None` for
/// anything that is not a dotted hostname.
pub fn normalize(raw: &str) -> Option<String> {
    let mut h = raw.trim().to_ascii_lowercase();
    if let Some(i) = h.find("://") {
        h = h[i + 3..].to_string();
    }
    if let Some(i) = h.rfind('@') {
        h = h[i + 1..].to_string();
    }
    h = h.split(['/', '?', '#']).next().unwrap_or("").to_string();
    h = h.split(':').next().unwrap_or("").to_string();
    let h = h.trim_start_matches("*.").trim_matches('.');
    if h.is_empty() || h.len() > 253 || !h.contains('.') {
        return None;
    }
    let valid = h.split('.').all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    });
    valid.then(|| h.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_strips_scheme_port_path_and_wildcard() {
        assert_eq!(
            normalize("https://API.example.com:443/x?y").as_deref(),
            Some("api.example.com")
        );
        assert_eq!(
            normalize("*.dev.example.com").as_deref(),
            Some("dev.example.com")
        );
        assert_eq!(
            normalize("user@mail.example.com").as_deref(),
            Some("mail.example.com")
        );
        assert_eq!(
            normalize("  Example.COM.  ").as_deref(),
            Some("example.com")
        );
    }

    #[test]
    fn normalize_rejects_non_hostnames() {
        assert_eq!(normalize("localhost"), None); // no dot
        assert_eq!(normalize(""), None);
        assert_eq!(normalize("bad_underscore.example.com"), None); // '_' invalid
        assert_eq!(normalize("-lead.example.com"), None);
    }

    #[test]
    fn keep_in_domain_filters_to_apex_and_subdomains() {
        let got = keep_in_domain(
            vec![
                "a.example.com".into(),
                "example.com".into(),
                "evil.com".into(),
                "notexample.com".into(),
                "x.sub.example.com".into(),
                "*.wild.example.com".into(),
            ],
            "example.com",
        );
        assert_eq!(
            got,
            vec![
                "a.example.com".to_string(),
                "example.com".to_string(),
                "x.sub.example.com".to_string(),
                "wild.example.com".to_string(),
            ]
        );
    }
}
