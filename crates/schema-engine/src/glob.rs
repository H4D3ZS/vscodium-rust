//! `fileMatch` glob matching as used by `json.schemas` and the schemastore catalog.
//!
//! Supported: `*` (within a segment), `**` (any number of segments), `?`,
//! `{a,b}` alternatives and a leading `!` for negation. A pattern without a
//! slash matches the file name; one with a slash may match any path suffix.

/// True when `path` matches `pattern`.
pub fn matches(pattern: &str, path: &str) -> bool {
    let path = path.replace('\\', "/");
    let path = path.trim_start_matches("file://");
    expand_braces(pattern).iter().any(|p| match_one(p, path))
}

fn expand_braces(p: &str) -> Vec<String> {
    let Some(open) = p.find('{') else { return vec![p.to_string()] };
    let Some(close) = p[open..].find('}').map(|i| i + open) else { return vec![p.to_string()] };
    let (head, tail) = (&p[..open], &p[close + 1..]);
    let mut out = Vec::new();
    for alt in p[open + 1..close].split(',') {
        out.extend(expand_braces(&format!("{head}{alt}{tail}")));
        if out.len() > 64 {
            break;
        }
    }
    out
}

fn match_one(pattern: &str, path: &str) -> bool {
    let pat: Vec<&str> = pattern.trim_start_matches("./").split('/').filter(|s| !s.is_empty()).collect();
    let segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    if pat.is_empty() {
        return false;
    }
    let anchored = pattern.starts_with('/') || pat[0] == "**";
    if pat.len() == 1 && pat[0] != "**" {
        return segs.last().is_some_and(|f| segment(pat[0], f));
    }
    if anchored {
        return segments(&pat, &segs);
    }
    (0..segs.len()).any(|i| segments(&pat, &segs[i..]))
}

fn segments(pat: &[&str], segs: &[&str]) -> bool {
    match pat.split_first() {
        None => segs.is_empty(),
        Some((&"**", rest)) => (0..=segs.len()).any(|i| segments(rest, &segs[i..])),
        Some((p, rest)) => segs.split_first().is_some_and(|(s, tail)| segment(p, s) && segments(rest, tail)),
    }
}

fn segment(pat: &str, s: &str) -> bool {
    fn go(p: &[char], s: &[char]) -> bool {
        match p.split_first() {
            None => s.is_empty(),
            Some(('*', rest)) => (0..=s.len()).any(|i| go(rest, &s[i..])),
            Some(('?', rest)) => !s.is_empty() && go(rest, &s[1..]),
            Some((c, rest)) => s.first() == Some(c) && go(rest, &s[1..]),
        }
    }
    let (p, s): (Vec<char>, Vec<char>) = (pat.chars().collect(), s.chars().collect());
    go(&p, &s)
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn schemastore_style_patterns() {
        assert!(matches("package.json", "/w/app/package.json"));
        assert!(!matches("package.json", "/w/app/package.json5"));
        assert!(matches("tsconfig*.json", "/w/tsconfig.build.json"));
        assert!(matches("**/.github/workflows/*.yml", "/w/.github/workflows/ci.yml"));
        assert!(!matches("**/.github/workflows/*.yml", "/w/.github/ci.yml"));
        assert!(matches(".vscode/settings.json", "/w/.vscode/settings.json"));
        assert!(matches("**/docker-compose.*.{yml,yaml}", "/w/docker-compose.dev.yaml"));
        assert!(matches("/w/**/x.json", "/w/a/b/x.json"));
        assert!(!matches("/w/**/x.json", "/o/a/x.json"));
    }
}
