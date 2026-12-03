//! Pure, offline link/form extraction for the crawler. Nothing here touches the
//! network: given a page body (and, for links, the page's base URL) it returns
//! the absolute links, the same-host test, and the forms it finds. Every
//! function is unit-tested offline against literal HTML.

/// Extract every `href=`/`src=` value (either quote style), resolve each against
/// `base`, and return the absolute URLs in document order. Values that fail to
/// resolve are dropped.
pub fn extract_links(html: &str, base: &url::Url) -> Vec<String> {
    attr_values(html, &["href", "src"])
        .into_iter()
        .filter_map(|v| base.join(v.trim()).ok().map(|u| u.to_string()))
        .collect()
}

/// True when `a` and `b` are absolute URLs sharing the same host (scheme and
/// port are ignored). Anything that is not a host-bearing URL is not same-host.
pub fn same_host(a: &str, b: &str) -> bool {
    match (url::Url::parse(a), url::Url::parse(b)) {
        (Ok(ua), Ok(ub)) => ua.host_str().is_some() && ua.host_str() == ub.host_str(),
        _ => false,
    }
}

/// A `<form>` discovered on a page.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct Form {
    pub action: String,
    pub method: String,
}

/// Extract every `<form>` opening tag's `action` and `method` (either quote
/// style), in document order. A missing `method` defaults to `get`; a missing
/// `action` is empty. Method is lowercased.
pub fn extract_forms(html: &str) -> Vec<Form> {
    let lower = html.to_ascii_lowercase();
    let mut forms = Vec::new();
    let mut from = 0;
    while let Some(rel) = lower[from..].find("<form") {
        let start = from + rel;
        let tag_end = lower[start..]
            .find('>')
            .map(|i| start + i)
            .unwrap_or(lower.len());
        let tag = html.get(start..tag_end).unwrap_or("");
        let action = first_attr(tag, "action").unwrap_or_default();
        let method = first_attr(tag, "method")
            .map(|m| m.to_ascii_lowercase())
            .unwrap_or_else(|| "get".to_string());
        forms.push(Form { action, method });
        from = (tag_end + 1).min(lower.len());
    }
    forms
}

/// First value of attribute `name` within `fragment`, if any.
fn first_attr(fragment: &str, name: &str) -> Option<String> {
    attr_values(fragment, &[name]).into_iter().next()
}

/// All quoted values (either `"` or `'`) of any attribute in `attrs`, in the
/// order they appear in `html`. Matching is case-insensitive; the returned
/// values keep their original case. Unquoted and unterminated values are skipped.
fn attr_values(html: &str, attrs: &[&str]) -> Vec<String> {
    let lower = html.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut hits: Vec<(usize, String)> = Vec::new();
    for attr in attrs {
        let needle = format!("{attr}=");
        let mut from = 0;
        while let Some(rel) = lower[from..].find(needle.as_str()) {
            let vstart = from + rel + needle.len();
            from = vstart;
            let quote = match bytes.get(vstart) {
                Some(&q) if q == b'"' || q == b'\'' => q,
                _ => continue,
            };
            let inner = vstart + 1;
            let Some(off) = lower[inner..].find(quote as char) else {
                continue;
            };
            let vend = inner + off;
            if let Some(v) = html.get(inner..vend) {
                hits.push((inner, v.to_string()));
            }
            from = vend + 1;
        }
    }
    hits.sort_by_key(|(pos, _)| *pos);
    hits.into_iter().map(|(_, v)| v).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_links_resolves_relative_and_absolute_both_quote_styles() {
        let base = url::Url::parse("https://ex.com/dir/page.html").unwrap();
        let html = r#"
            <a href="about.html">rel double</a>
            <a href='/root.html'>abs-path single</a>
            <img src="https://cdn.ex.com/x.png">
            <script src='/js/app.js'></script>
        "#;
        let links = extract_links(html, &base);
        assert_eq!(links.len(), 4);
        assert!(links.contains(&"https://ex.com/dir/about.html".to_string()));
        assert!(links.contains(&"https://ex.com/root.html".to_string()));
        assert!(links.contains(&"https://cdn.ex.com/x.png".to_string()));
        assert!(links.contains(&"https://ex.com/js/app.js".to_string()));
    }

    #[test]
    fn same_host_ignores_scheme_and_port_but_not_subdomain() {
        assert!(same_host("https://ex.com/a", "http://ex.com:8080/b?q=1"));
        assert!(!same_host("https://ex.com", "https://sub.ex.com"));
        assert!(!same_host("not a url", "https://ex.com"));
    }

    #[test]
    fn extract_forms_reads_action_and_method_both_quote_styles() {
        let html = r#"
            <form action="/login" method="POST">...</form>
            <form method='get' action='/search'>...</form>
            <form>no attrs</form>
        "#;
        let forms = extract_forms(html);
        assert_eq!(
            forms,
            vec![
                Form {
                    action: "/login".to_string(),
                    method: "post".to_string(),
                },
                Form {
                    action: "/search".to_string(),
                    method: "get".to_string(),
                },
                Form {
                    action: String::new(),
                    method: "get".to_string(),
                },
            ]
        );
    }
}
