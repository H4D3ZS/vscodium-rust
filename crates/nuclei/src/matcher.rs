//! The matcher engine. Pure: it evaluates parsed [`Matcher`]s against a
//! [`Response`] with no I/O, so it is fully unit-tested offline.

use crate::template::{Condition, Matcher};

/// The part of an HTTP response a matcher or extractor reads.
#[derive(Debug, Clone, Default)]
pub struct Response {
    pub status: u16,
    /// Header name (lowercased) → value.
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Response {
    /// The text of a named `part`: `body` (default), `header`/`headers`, or
    /// `all`/`response` (headers + body).
    pub fn part(&self, part: &str) -> String {
        match part {
            "header" | "headers" => self.header_block(),
            "all" | "response" => format!("{}\n{}", self.header_block(), self.body),
            _ => self.body.clone(),
        }
    }

    fn header_block(&self) -> String {
        self.headers
            .iter()
            .map(|(k, v)| format!("{k}: {v}"))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// Evaluate a matcher list under its combinator. An empty list never matches.
pub fn run_matchers(matchers: &[Matcher], condition: Condition, resp: &Response) -> bool {
    if matchers.is_empty() {
        return false;
    }
    match condition {
        Condition::And => matchers.iter().all(|m| matches(m, resp)),
        Condition::Or => matchers.iter().any(|m| matches(m, resp)),
    }
}

/// Evaluate one matcher, honouring `negative`. Unsupported `type`s (e.g. `dsl`,
/// `binary`) evaluate to a non-match rather than an error.
pub fn matches(m: &Matcher, resp: &Response) -> bool {
    let hit = match m.kind.as_str() {
        "status" => m.status.contains(&resp.status),
        "size" => m.size.contains(&resp.body.len()),
        "word" => match_words(m, &resp.part(&m.part)),
        "regex" => match_regex(m, &resp.part(&m.part)),
        _ => false,
    };
    hit ^ m.negative
}

fn match_words(m: &Matcher, hay: &str) -> bool {
    if m.words.is_empty() {
        return false;
    }
    let lowered;
    let hay = if m.case_insensitive {
        lowered = hay.to_ascii_lowercase();
        lowered.as_str()
    } else {
        hay
    };
    let contains = |w: &String| {
        if m.case_insensitive {
            hay.contains(&w.to_ascii_lowercase())
        } else {
            hay.contains(w)
        }
    };
    match m.condition {
        Condition::And => m.words.iter().all(contains),
        Condition::Or => m.words.iter().any(contains),
    }
}

fn match_regex(m: &Matcher, hay: &str) -> bool {
    if m.regex.is_empty() {
        return false;
    }
    let test = |pat: &String| {
        crate::regex_cache::compiled(pat)
            .map(|re| re.is_match(hay))
            .unwrap_or(false)
    };
    match m.condition {
        Condition::And => m.regex.iter().all(test),
        Condition::Or => m.regex.iter().any(test),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::template::Matcher;

    fn resp() -> Response {
        Response {
            status: 200,
            headers: vec![
                ("server".into(), "nginx".into()),
                ("content-type".into(), "text/html".into()),
            ],
            body: "<h1>Admin Panel</h1> version 1.2.3".into(),
        }
    }

    fn m(kind: &str) -> Matcher {
        Matcher {
            kind: kind.into(),
            part: "body".into(),
            ..Default::default()
        }
    }

    #[test]
    fn status_matcher() {
        let mut ok = m("status");
        ok.status = vec![200, 301];
        assert!(matches(&ok, &resp()));
        let mut bad = m("status");
        bad.status = vec![404];
        assert!(!matches(&bad, &resp()));
    }

    #[test]
    fn word_matcher_condition_and_case_insensitivity() {
        let mut and = m("word");
        and.words = vec!["Admin".into(), "version".into()];
        and.condition = Condition::And;
        assert!(matches(&and, &resp()));

        let mut miss = m("word");
        miss.words = vec!["Admin".into(), "absent".into()];
        miss.condition = Condition::And;
        assert!(!matches(&miss, &resp()));

        let mut ci = m("word");
        ci.words = vec!["ADMIN PANEL".into()];
        ci.case_insensitive = true;
        assert!(matches(&ci, &resp()));
    }

    #[test]
    fn regex_negative_and_header_part() {
        let mut re = m("regex");
        re.regex = vec![r"version \d+\.\d+\.\d+".into()];
        assert!(matches(&re, &resp()));
        re.negative = true;
        assert!(!matches(&re, &resp()));

        let mut header = m("word");
        header.part = "header".into();
        header.words = vec!["nginx".into()];
        assert!(matches(&header, &resp()));
    }

    #[test]
    fn run_matchers_combines_and_empty_never_matches() {
        let mut status = m("status");
        status.status = vec![200];
        let mut word = m("word");
        word.words = vec!["absent".into()];
        assert!(run_matchers(
            &[status.clone(), word.clone()],
            Condition::Or,
            &resp()
        ));
        assert!(!run_matchers(&[status, word], Condition::And, &resp()));
        assert!(!run_matchers(&[], Condition::Or, &resp()));
    }
}
