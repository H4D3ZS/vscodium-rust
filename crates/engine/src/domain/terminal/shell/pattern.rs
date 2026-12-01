//! Shell pattern matching: `*`, `?`, `[...]`.
//!
//! One implementation, three users — pathname globbing, `case` patterns, and
//! the `${v#pat}` / `${v%pat}` prefix and suffix strips. They are the same
//! language, and having them agree is the difference between `case $f in *.rs)`
//! and `ls *.rs` selecting the same files.
//!
//! Not regular expressions: `*` matches any run of characters including none,
//! `?` exactly one, `[abc]` / `[a-z]` / `[!a-z]` a class. Backtracking is
//! iterative rather than recursive, so a pathological pattern cannot blow the
//! stack.

/// Does `text` match `pattern`?
///
/// `period_special` makes a leading `.` require an explicit `.` in the pattern,
/// which is why `ls *` does not list dotfiles. Off for `case` and the strip
/// operators, where no such rule applies.
pub fn matches(pattern: &str, text: &str, period_special: bool) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();

    // A leading period is only matched by a literal period.
    if period_special && t.first() == Some(&'.') {
        // `\.` counts: a quoted dot is still a literal dot, which is how
        // `'.'*` reaches the dotfiles it names.
        let starts_literal =
            matches!(p.first(), Some('.')) || (p.first(), p.get(1)) == (Some(&'\\'), Some(&'.'));
        if !starts_literal {
            return false;
        }
    }
    match_from(&p, &t)
}

/// Iterative glob match with backtracking on the last `*`.
fn match_from(p: &[char], t: &[char]) -> bool {
    let (mut pi, mut ti) = (0usize, 0usize);
    // Where to resume if the current attempt fails.
    let mut star: Option<(usize, usize)> = None;

    while ti < t.len() {
        if pi < p.len() {
            match p[pi] {
                '*' => {
                    // Collapse runs of `*`, then try matching nothing first.
                    while pi < p.len() && p[pi] == '*' {
                        pi += 1;
                    }
                    if pi == p.len() {
                        return true; // trailing star matches the rest
                    }
                    star = Some((pi, ti));
                    continue;
                }
                '?' => {
                    pi += 1;
                    ti += 1;
                    continue;
                }
                '[' => {
                    if let Some((next_pi, ok)) = match_class(p, pi, t[ti]) {
                        if ok {
                            pi = next_pi;
                            ti += 1;
                            continue;
                        }
                    } else {
                        // An unterminated `[` is a literal bracket, which is
                        // what every shell does rather than erroring.
                        if t[ti] == '[' {
                            pi += 1;
                            ti += 1;
                            continue;
                        }
                    }
                }
                '\\' if pi + 1 < p.len() => {
                    if p[pi + 1] == t[ti] {
                        pi += 2;
                        ti += 1;
                        continue;
                    }
                }
                c if c == t[ti] => {
                    pi += 1;
                    ti += 1;
                    continue;
                }
                _ => {}
            }
        }
        // Mismatch: back up to just after the last `*` and consume one more
        // character of the text.
        match star {
            Some((spi, sti)) => {
                pi = spi;
                ti = sti + 1;
                star = Some((spi, ti));
            }
            None => return false,
        }
    }

    // Text exhausted: the rest of the pattern must be stars.
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// Match one `[...]` class. Returns `(index after the class, matched)`, or
/// `None` when the class is unterminated.
fn match_class(p: &[char], start: usize, c: char) -> Option<(usize, bool)> {
    let mut i = start + 1;
    let negated = matches!(p.get(i), Some('!') | Some('^'));
    if negated {
        i += 1;
    }
    // A `]` immediately after the (possibly negated) opening is a literal.
    let mut first = true;
    let mut found = false;

    while i < p.len() {
        if p[i] == ']' && !first {
            return Some((i + 1, found != negated));
        }
        first = false;

        // A range, unless the `-` is last in the class.
        if i + 2 < p.len() && p[i + 1] == '-' && p[i + 2] != ']' {
            let (lo, hi) = (p[i], p[i + 2]);
            if lo <= c && c <= hi {
                found = true;
            }
            i += 3;
            continue;
        }
        if p[i] == '\\' && i + 1 < p.len() {
            if p[i + 1] == c {
                found = true;
            }
            i += 2;
            continue;
        }
        if p[i] == c {
            found = true;
        }
        i += 1;
    }
    None // no closing bracket
}

/// Does the pattern contain anything that needs expanding?
///
/// Worth knowing: a word with no metacharacters is used as-is, so a path that
/// does not exist still reaches the command and produces its own error rather
/// than silently vanishing.
pub fn has_metacharacters(s: &str) -> bool {
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                chars.next();
            }
            '*' | '?' | '[' => return true,
            _ => {}
        }
    }
    false
}

/// Strip the shortest or longest matching prefix — `${v#pat}` / `${v##pat}`.
pub fn strip_prefix(text: &str, pattern: &str, longest: bool) -> String {
    let chars: Vec<char> = text.chars().collect();
    let range: Vec<usize> = if longest {
        (0..=chars.len()).rev().collect()
    } else {
        (0..=chars.len()).collect()
    };
    for n in range {
        let head: String = chars[..n].iter().collect();
        if matches(pattern, &head, false) {
            return chars[n..].iter().collect();
        }
    }
    text.to_string()
}

/// Strip the shortest or longest matching suffix — `${v%pat}` / `${v%%pat}`.
pub fn strip_suffix(text: &str, pattern: &str, longest: bool) -> String {
    let chars: Vec<char> = text.chars().collect();
    let range: Vec<usize> = if longest {
        (0..=chars.len()).collect()
    } else {
        (0..=chars.len()).rev().collect()
    };
    for n in range {
        let tail: String = chars[n..].iter().collect();
        if matches(pattern, &tail, false) {
            return chars[..n].iter().collect();
        }
    }
    text.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(pat: &str, text: &str) -> bool {
        matches(pat, text, false)
    }

    #[test]
    fn literals_match_exactly() {
        assert!(m("abc", "abc"));
        assert!(!m("abc", "abd"));
        assert!(!m("abc", "ab"));
        assert!(!m("ab", "abc"));
        assert!(m("", ""));
        assert!(!m("", "a"));
    }

    #[test]
    fn star_matches_any_run_including_empty() {
        assert!(m("*", ""));
        assert!(m("*", "anything at all"));
        assert!(m("*.rs", "main.rs"));
        assert!(m("*.rs", ".rs"));
        assert!(!m("*.rs", "main.rst"));
        assert!(m("src/*", "src/main.rs"));
        assert!(m("a*b*c", "axxbyyc"));
        assert!(!m("a*b*c", "axxbyy"));
    }

    #[test]
    fn question_matches_exactly_one_character() {
        assert!(m("?", "a"));
        assert!(!m("?", ""));
        assert!(!m("?", "ab"));
        assert!(m("a?c", "abc"));
        assert!(!m("a?c", "ac"));
        assert!(m("??", "ab"));
    }

    #[test]
    fn classes_and_ranges() {
        assert!(m("[abc]", "b"));
        assert!(!m("[abc]", "d"));
        assert!(m("[a-z]", "q"));
        assert!(!m("[a-z]", "Q"));
        assert!(m("[a-zA-Z0-9]", "7"));
        assert!(m("file[0-9].txt", "file3.txt"));
        assert!(!m("file[0-9].txt", "fileX.txt"));
    }

    #[test]
    fn negated_classes_in_both_spellings() {
        for pat in ["[!abc]", "[^abc]"] {
            assert!(m(pat, "d"), "{pat}");
            assert!(!m(pat, "a"), "{pat}");
        }
        assert!(m("[!0-9]", "x"));
        assert!(!m("[!0-9]", "5"));
    }

    #[test]
    fn a_closing_bracket_can_be_a_class_member() {
        // `[]]` matches a literal `]` — the first `]` is not a terminator.
        assert!(m("[]]", "]"));
        assert!(m("[]a]", "a"));
        assert!(!m("[]a]", "b"));
    }

    #[test]
    fn a_trailing_dash_is_literal() {
        assert!(m("[a-]", "-"));
        assert!(m("[a-]", "a"));
        assert!(!m("[a-]", "b"));
    }

    #[test]
    fn an_unterminated_bracket_is_a_literal_bracket() {
        // Every shell does this rather than erroring.
        assert!(m("[abc", "[abc"));
        assert!(!m("[abc", "a"));
    }

    #[test]
    fn backslash_escapes_a_metacharacter() {
        assert!(m(r"\*", "*"));
        assert!(!m(r"\*", "anything"));
        assert!(m(r"a\?b", "a?b"));
        assert!(!m(r"a\?b", "axb"));
    }

    #[test]
    fn a_leading_period_needs_an_explicit_period() {
        // Why `ls *` does not list dotfiles.
        assert!(!matches("*", ".bashrc", true));
        assert!(matches(".*", ".bashrc", true));
        assert!(matches("*", "visible", true));
        // And off, for `case` and the strip operators.
        assert!(matches("*", ".bashrc", false));
    }

    #[test]
    fn backtracking_does_not_blow_up_on_a_pathological_pattern() {
        // The classic exponential case for a naive recursive matcher.
        let pat = "*a*a*a*a*a*a*a*a*a*a*b";
        let text = "a".repeat(64);
        assert!(!m(pat, &text), "no match, and it must terminate");
        let text = format!("{}b", "a".repeat(64));
        assert!(m(pat, &text));
    }

    #[test]
    fn consecutive_stars_collapse() {
        assert!(m("**", "abc"));
        assert!(m("a***b", "ab"));
        assert!(m("a***b", "axyzb"));
    }

    #[test]
    fn metacharacters_are_detected_for_the_fast_path() {
        assert!(has_metacharacters("*.rs"));
        assert!(has_metacharacters("file?.txt"));
        assert!(has_metacharacters("[ab]c"));
        assert!(!has_metacharacters("plain/path.rs"));
        // An escaped metacharacter is not one.
        assert!(!has_metacharacters(r"literal\*star"));
    }

    #[test]
    fn prefix_stripping_shortest_and_longest() {
        // The documented example: ${path#*/} vs ${path##*/}.
        assert_eq!(strip_prefix("a/b/c", "*/", false), "b/c");
        assert_eq!(strip_prefix("a/b/c", "*/", true), "c");
        // No match leaves the value alone.
        assert_eq!(strip_prefix("abc", "x*", false), "abc");
        // An exact strip.
        assert_eq!(strip_prefix("prefix-rest", "prefix-", false), "rest");
    }

    #[test]
    fn suffix_stripping_shortest_and_longest() {
        assert_eq!(strip_suffix("a.tar.gz", ".*", false), "a.tar");
        assert_eq!(strip_suffix("a.tar.gz", ".*", true), "a");
        assert_eq!(strip_suffix("main.rs", ".rs", false), "main");
        assert_eq!(strip_suffix("abc", "*x", false), "abc");
    }

    #[test]
    fn stripping_handles_non_ascii_without_panicking() {
        // Byte slicing here would panic; these are char operations.
        assert_eq!(strip_prefix("héllo/wörld", "*/", false), "wörld");
        assert_eq!(strip_suffix("café.tar.gz", ".*", true), "café");
    }
}
