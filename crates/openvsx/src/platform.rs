//! Open VSX `targetPlatform` selection.

use std::collections::HashMap;

/// The Open VSX target platform string of the machine we run on.
pub fn host_platform() -> &'static str {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => "darwin-arm64",
        ("macos", _) => "darwin-x64",
        ("linux", "aarch64") => "linux-arm64",
        ("linux", "arm") => "linux-armhf",
        ("linux", _) => "linux-x64",
        ("windows", "aarch64") => "win32-arm64",
        ("windows", _) => "win32-x64",
        _ => "universal",
    }
}

/// Acceptable platforms for `host`, best first; always ends in `universal`.
pub fn candidates(host: &str) -> Vec<&str> {
    let mut v = vec![host];
    // Intel builds run under Rosetta on Apple silicon, as a last native-ish resort.
    if host == "darwin-arm64" {
        v.push("darwin-x64");
    }
    v.push("universal");
    v
}

/// First candidate platform that has a build, with its download URL.
pub fn pick<'a>(host: &str, downloads: &'a HashMap<String, String>) -> Option<(String, &'a str)> {
    candidates(host)
        .into_iter()
        .find_map(|p| downloads.get(p).map(|u| (p.to_string(), u.as_str())))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(keys: &[&str]) -> HashMap<String, String> {
        keys.iter().map(|k| (k.to_string(), format!("https://x/{k}"))).collect()
    }

    #[test]
    fn prefers_exact_then_universal() {
        let d = map(&["linux-x64", "universal"]);
        assert_eq!(pick("linux-x64", &d).unwrap().0, "linux-x64");
        assert_eq!(pick("darwin-arm64", &d).unwrap().0, "universal");
    }

    #[test]
    fn none_when_no_candidate() {
        assert!(pick("win32-x64", &map(&["linux-x64"])).is_none());
    }
}
