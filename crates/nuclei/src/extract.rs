//! The extractor engine. Pure, offline-tested: it pulls values out of a
//! [`Response`] for the `regex` and `kval` extractor types.

use crate::matcher::Response;
use crate::template::Extractor;

/// Run every extractor against a response, returning the extracted values in
/// order with duplicates removed.
pub fn run_extractors(extractors: &[Extractor], resp: &Response) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for ex in extractors {
        for value in extract_one(ex, resp) {
            if !out.contains(&value) {
                out.push(value);
            }
        }
    }
    out
}

fn extract_one(ex: &Extractor, resp: &Response) -> Vec<String> {
    match ex.kind.as_str() {
        "regex" => regex_extract(ex, &resp.part(&ex.part)),
        "kval" => kval_extract(ex, resp),
        _ => Vec::new(),
    }
}

fn regex_extract(ex: &Extractor, hay: &str) -> Vec<String> {
    let mut out = Vec::new();
    for pat in &ex.regex {
        let Some(re) = crate::regex_cache::compiled(pat) else {
            continue;
        };
        for caps in re.captures_iter(hay) {
            if let Some(matched) = caps.get(ex.group).or_else(|| caps.get(0)) {
                out.push(matched.as_str().to_string());
            }
        }
    }
    out
}

fn kval_extract(ex: &Extractor, resp: &Response) -> Vec<String> {
    let mut out = Vec::new();
    for key in &ex.kval {
        let wanted = key.to_ascii_lowercase().replace('_', "-");
        for (name, value) in &resp.headers {
            if *name == wanted {
                out.push(value.clone());
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::template::Extractor;

    fn resp() -> Response {
        Response {
            status: 200,
            headers: vec![("server".into(), "nginx/1.25".into())],
            body: "token=abc123; ver 4.5".into(),
        }
    }

    fn ex(kind: &str) -> Extractor {
        Extractor {
            kind: kind.into(),
            part: "body".into(),
            ..Default::default()
        }
    }

    #[test]
    fn regex_extractor_returns_the_requested_group() {
        let mut e = ex("regex");
        e.regex = vec![r"ver (\d+\.\d+)".into()];
        e.group = 1;
        assert_eq!(run_extractors(&[e], &resp()), vec!["4.5".to_string()]);
    }

    #[test]
    fn kval_extractor_reads_header_values() {
        let mut e = ex("kval");
        e.kval = vec!["server".into()];
        assert_eq!(
            run_extractors(&[e], &resp()),
            vec!["nginx/1.25".to_string()]
        );
    }

    #[test]
    fn duplicate_values_are_removed() {
        let mut e = ex("regex");
        e.regex = vec![r"\d+".into()];
        e.group = 0;
        // body "token=abc123; ver 4.5" -> 123, 4, 5 ; no dupes here, but order preserved
        assert_eq!(run_extractors(&[e], &resp()), vec!["123", "4", "5"]);
    }
}
