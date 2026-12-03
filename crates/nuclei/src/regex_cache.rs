//! Process-wide cache of compiled regexes.
//!
//! A scan re-evaluates the same template patterns against many responses;
//! compiling once and reusing turns a per-match `Regex::new` (which parses and
//! builds the DFA every time) into a lock + hashmap lookup. Patterns that don't
//! compile are cached as `None`, so a bad pattern is parsed at most once and the
//! caller skips it exactly as it did before.

use regex::Regex;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

fn cache() -> &'static Mutex<HashMap<String, Option<Arc<Regex>>>> {
    static C: OnceLock<Mutex<HashMap<String, Option<Arc<Regex>>>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The compiled form of `pat`, or `None` if it does not compile. Cached by the
/// pattern string across the whole process.
pub fn compiled(pat: &str) -> Option<Arc<Regex>> {
    if let Ok(map) = cache().lock() {
        if let Some(entry) = map.get(pat) {
            return entry.clone();
        }
    }
    let built = Regex::new(pat).ok().map(Arc::new);
    if let Ok(mut map) = cache().lock() {
        map.insert(pat.to_string(), built.clone());
    }
    built
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caches_and_reuses() {
        let a = compiled(r"foo\d+").unwrap();
        let b = compiled(r"foo\d+").unwrap();
        assert!(Arc::ptr_eq(&a, &b));
        assert!(a.is_match("foo42"));
    }

    #[test]
    fn invalid_pattern_is_none() {
        assert!(compiled(r"(unterminated").is_none());
    }
}
