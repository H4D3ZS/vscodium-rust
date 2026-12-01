//! Char-boundary-safe string trimming.

/// Longest prefix of `s` that is at most `max` bytes and ends on a char boundary.
pub fn clip(s: &str, max: usize) -> &str {
    let mut end = max.min(s.len());
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// Drop the oldest text so `s` is at most `cap` bytes. The cut moves forward to
/// the next char boundary, because `String::drain` panics inside a character.
pub fn drain_front_to_cap(s: &mut String, cap: usize) {
    if s.len() <= cap {
        return;
    }
    let mut cut = s.len() - cap;
    while !s.is_char_boundary(cut) {
        cut += 1;
    }
    s.drain(..cut);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clip_respects_char_boundaries() {
        assert_eq!(clip("héllo", 2), "h");
        assert_eq!(clip("abc", 10), "abc");
        assert_eq!(clip("🦀", 3), "");
    }

    #[test]
    fn drain_front_to_cap_keeps_the_newest_text() {
        let mut s = String::from("abcdef");
        drain_front_to_cap(&mut s, 10);
        assert_eq!(s, "abcdef");
        drain_front_to_cap(&mut s, 4);
        assert_eq!(s, "cdef");
        drain_front_to_cap(&mut s, 0);
        assert_eq!(s, "");
    }

    #[test]
    fn drain_front_to_cap_never_splits_a_multibyte_char() {
        for text in ["éééé", "a€b€c€", "🦀🦀🦀", "héllo wörld ✓"] {
            for cap in 0..=text.len() {
                let mut s = text.to_string();
                drain_front_to_cap(&mut s, cap);
                assert!(s.len() <= cap, "{text} cap {cap} left {s}");
                assert!(text.ends_with(&s));
                assert!(s.len() + 4 > cap.min(text.len()));
            }
        }
    }
}
