//! Pure text guards used by the agent loop: UTF-8-safe truncation and
//! degenerate-generation detectors.
/// Truncate `s` to at most `max` bytes without splitting a UTF-8 character.
/// Plain `&s[..max]` panics when `max` lands inside a multi-byte sequence.
pub fn truncate_bytes(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut end = max;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// Detect a collapse into punctuation / line-noise ("morse code"): a weak
/// quant loses coherence and falls into a high-frequency symbol attractor
/// (`/\.,;'"=|_-` …). Not necessarily periodic, so `degenerate_loop_start`
/// misses it. Trips when the tail window is overwhelmingly non-word symbols
/// with almost no real words; returns the offset where the collapse began.
pub fn symbol_collapse_start(text: &str) -> Option<usize> {
    const WINDOW: usize = 400;
    const MIN_LEN: usize = 200;
    if text.len() < MIN_LEN {
        return None;
    }
    // char-safe tail
    let mut start = text.len().saturating_sub(WINDOW);
    while start > 0 && !text.is_char_boundary(start) {
        start -= 1;
    }
    let tail = &text[start..];

    let is_noise = |c: char| {
        matches!(
            c,
            '/' | '\\'
                | '.'
                | ','
                | ';'
                | ':'
                | '\''
                | '"'
                | '='
                | '|'
                | '_'
                | '-'
                | '<'
                | '>'
                | '~'
                | '^'
                | '*'
                | '`'
                | '('
                | ')'
                | '['
                | ']'
                | '{'
                | '}'
                | '+'
                | '#'
                | '@'
                | '!'
                | '?'
                | '&'
                | '%'
                | '$'
        )
    };
    let alnum = tail.chars().filter(|c| c.is_alphanumeric()).count();
    let noise = tail.chars().filter(|&c| is_noise(c)).count();
    let total = tail.chars().count().max(1);

    // A "word" = 3+ consecutive alphabetic chars with a vowel.
    let words = tail
        .split(|c: char| !c.is_alphabetic())
        .filter(|w| w.len() >= 3 && w.chars().any(|c| "aeiouAEIOU".contains(c)))
        .count();

    if noise * 100 / total >= 55 && alnum * 100 / total <= 20 && words <= 2 {
        // Collapse confirmed. Keep everything up to and including the last real
        // word (3+ letters with a vowel) plus its trailing punctuation; the
        // rest is line-noise.
        let mut last_word_end = 0usize;
        let (mut cur_len, mut cur_vowel) = (0usize, false);
        for (i, c) in text.char_indices() {
            if c.is_alphabetic() {
                cur_len += 1;
                if "aeiouAEIOU".contains(c) {
                    cur_vowel = true;
                }
            } else {
                if cur_len >= 3 && cur_vowel {
                    last_word_end = i;
                }
                cur_len = 0;
                cur_vowel = false;
            }
        }
        if cur_len >= 3 && cur_vowel {
            last_word_end = text.len();
        }
        let mut cut = last_word_end;
        for (i, c) in text[last_word_end..].char_indices() {
            if c.is_whitespace()
                || matches!(
                    c,
                    '.' | ',' | ';' | ':' | '!' | '?' | ')' | ']' | '}' | '"' | '\''
                )
            {
                cut = last_word_end + i + c.len_utf8();
            } else {
                break;
            }
        }
        return Some(cut.min(text.len()));
    }
    None
}

/// Detect a degenerate repetition loop in a growing generation buffer.
///
/// A ~2.5-bit quant of a large MoE can lock into repeating a phrase, a line,
/// or a whole sentence in its reasoning — the "Thought for 2m…" hang with no
/// tool call. The inter-token watchdog never fires (tokens *are* flowing) and
/// the tool-call stuck-loop guard never sees it (no tool calls yet), so the
/// turn burns the entire `max_tokens` budget on garbage.
///
/// This scans the tail for a repeating period `p` (covers single-char, word,
/// line and paragraph loops in one check): if `tail[-p..] == tail[-2p..-p] ==
/// tail[-3p..-2p]`, the text is cycling. Returns the byte offset in `text`
/// where the cycling began, so the caller can keep the clean prefix and drop
/// the degenerate tail.
pub fn degenerate_loop_start(text: &str) -> Option<usize> {
    // Only look once there's enough tail to be sure it's a loop, not a list.
    const WINDOW: usize = 1600;
    const MIN_PERIOD: usize = 12;
    const MAX_PERIOD: usize = 400;
    const MIN_REPEATS: usize = 3;

    let bytes = text.as_bytes();
    let n = bytes.len();
    if n < MIN_PERIOD * (MIN_REPEATS + 1) {
        return None;
    }
    let win_start = n.saturating_sub(WINDOW);
    let tail = &bytes[win_start..];
    let tn = tail.len();

    let max_p = MAX_PERIOD.min(tn / (MIN_REPEATS + 1));
    for p in MIN_PERIOD..=max_p {
        // Compare the last `p` bytes against the preceding blocks of `p`.
        let last = &tail[tn - p..];
        let mut repeats = 1usize;
        while (repeats + 1) * p <= tn && &tail[tn - (repeats + 1) * p..tn - repeats * p] == last {
            repeats += 1;
        }
        if repeats >= MIN_REPEATS {
            // Extend the periodic region backward byte-by-byte to the true start
            // of the cycle (block stepping can leave a partial period attached to
            // the clean prefix).
            let mut start_in_tail = tn - repeats * p;
            while start_in_tail > 0 && tail[start_in_tail - 1] == tail[start_in_tail - 1 + p] {
                start_in_tail -= 1;
            }
            // Keep one clean copy of the repeated unit; drop everything after it.
            let cut_in_tail = (start_in_tail + p).min(tn);
            let mut cut = (win_start + cut_in_tail).min(n);
            // Land on a UTF-8 boundary.
            while cut > 0 && !text.is_char_boundary(cut) {
                cut -= 1;
            }
            return Some(cut);
        }
    }
    None
}

#[cfg(test)]
mod degenerate_loop_tests {
    use super::degenerate_loop_start;

    #[test]
    fn clean_prose_is_not_flagged() {
        let s = "I need to explore the repository structure and then analyze the files \
                 for potential problems. Let me start by listing the top-level directories \
                 and reading the manifest so I understand how the crate is laid out.";
        assert_eq!(degenerate_loop_start(s), None);
    }

    #[test]
    fn a_repeated_sentence_is_caught_and_cut_after_one_copy() {
        let sentence = "The user wants me to audit the entire codebase for bugs, dead code, \
                        and architectural issues. I need to explore the repository. ";
        let looped = format!(
            "Okay. {}{}{}{}{}",
            sentence, sentence, sentence, sentence, sentence
        );
        let cut = degenerate_loop_start(&looped).expect("loop must be detected");
        // At least three of the five copies are dropped...
        assert!(
            looped.len() - cut >= 3 * sentence.len(),
            "cut {} kept too much",
            cut
        );
        // ...and no more than one copy is kept.
        assert!(looped[..cut].matches("audit the entire codebase").count() <= 1);
    }

    #[test]
    fn single_char_spam_is_caught() {
        let s = format!("working{}", "x".repeat(500));
        let cut = degenerate_loop_start(&s).expect("char spam must be detected");
        assert!(cut <= "working".len() + 12);
    }

    #[test]
    fn a_short_numbered_list_is_not_a_loop() {
        let s = "1. first item here\n2. second item here\n3. third item here\n4. fourth item\n";
        assert_eq!(degenerate_loop_start(s), None);
    }

    #[test]
    fn cut_lands_on_a_utf8_boundary() {
        let unit = "café ✓ ";
        let s = unit.repeat(60);
        let cut = degenerate_loop_start(&s).expect("detected");
        assert!(s.is_char_boundary(cut));
    }
}

#[cfg(test)]
mod symbol_collapse_tests {
    use super::symbol_collapse_start;

    #[test]
    fn morse_code_line_noise_is_caught() {
        let lead = "Let me start by listing the directory contents so I understand the layout. ";
        let noise = r#"\n\/. `` \\/ .\\n// \./ // \n/// /// // \n// \n// .. ///\n// .. . /. //\n/. . /. //\n \\\. / \\/. \\\. '/.'/;/;'/,'; = ,= ,= ,= "=","=","=",== =""#;
        let s = format!("{lead}{}", noise.repeat(4));
        let cut = symbol_collapse_start(&s).expect("collapse must be detected");
        assert!(cut <= lead.len() + 40, "cut {cut} kept too much noise");
        assert!(s.is_char_boundary(cut));
    }

    #[test]
    fn normal_prose_and_code_are_not_flagged() {
        assert_eq!(
            symbol_collapse_start(
                "I'll read src/main.rs, check the imports, and run `cargo test` to see \
                 what breaks. The error mentions a lifetime, so it's probably in the \
                 borrow at line 42 — let me look there first."
            ),
            None
        );
        // A dense but legitimate snippet: still has real words.
        assert_eq!(
            symbol_collapse_start(
                "let x = foo(&bar[0..n], |a, b| a.cmp(&b)).map(|v| v * 2).sum::<i64>(); \
                 assert_eq!(x, expected_total_here);"
            ),
            None
        );
    }

    #[test]
    fn short_buffers_are_ignored() {
        assert_eq!(symbol_collapse_start("//// .... ==="), None);
    }
}
