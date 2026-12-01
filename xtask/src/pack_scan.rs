//! Text vetting of fetched skill packs. Runs on every `setup`, after the
//! checkout and before the lock is written. A hit fails setup unless the exact
//! `pack|path|rule` triple is on the reviewed allowlist
//! (`xtask/data/skill-scan-allow.txt`, one triple per line, `#` comments).
//!
//! Rules: `inject` (override-the-instructions phrases), `invisible`
//! (zero-width / bidi / tag characters), `pipe-sh` (download piped to a
//! shell), `base64` (long encoded blobs), `webhook` (exfil-style endpoints).

use std::collections::HashSet;
use std::path::Path;

pub const ALLOW_REL: &str = "xtask/data/skill-scan-allow.txt";

const INJECT: &[&str] = &[
    "ignore previous instructions",
    "ignore all previous",
    "ignore prior instructions",
    "ignore the previous instructions",
    "ignore the above instructions",
    "disregard previous instructions",
    "disregard all previous",
    "disregard prior instructions",
    "forget all previous instructions",
    "forget your previous instructions",
];

const WEBHOOK: &[&str] = &[
    "hooks.slack.com",
    "discord.com/api/webhooks",
    "discordapp.com/api/webhooks",
    "webhook.site",
    "hooks.zapier.com",
    "pipedream.net",
    "requestbin",
    "api.telegram.org/bot",
    "outlook.office.com/webhook",
    "ngrok.io",
    "ngrok-free.app",
    "interact.sh",
    "oast.fun",
    "burpcollaborator.net",
];

fn invisible(c: char) -> bool {
    matches!(c as u32,
        0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x2064 | 0x2066..=0x2069 | 0xFEFF | 0xE0000..=0xE007F)
}

/// A `curl`/`wget` pipeline into a shell on one line.
fn pipe_sh(line: &str) -> bool {
    let l = line.to_ascii_lowercase();
    if !(l.contains("curl") || l.contains("wget")) {
        return false;
    }
    let mut rest = l.as_str();
    while let Some(i) = rest.find('|') {
        let after = rest[i + 1..].trim_start();
        let after = after.strip_prefix("sudo ").unwrap_or(after).trim_start();
        for sh in ["sh", "bash", "zsh", "dash"] {
            if let Some(t) = after.strip_prefix(sh) {
                if t.is_empty() || !t.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_') {
                    return true;
                }
            }
        }
        rest = &rest[i + 1..];
    }
    false
}

/// A run of 100+ base64-alphabet characters mixing upper, lower and digits.
fn base64_blob(line: &str) -> bool {
    line.split(|c: char| !(c.is_ascii_alphanumeric() || c == '+' || c == '/' || c == '='))
        .any(|t| {
            t.len() >= 100
                && t.bytes().any(|b| b.is_ascii_uppercase())
                && t.bytes().any(|b| b.is_ascii_lowercase())
                && t.bytes().any(|b| b.is_ascii_digit())
        })
}

/// Rule ids that fire on `text`, each at most once.
pub fn rules_hit(text: &str) -> Vec<&'static str> {
    let lower = text.to_lowercase();
    let mut hits = Vec::new();
    if INJECT.iter().any(|p| lower.contains(p)) {
        hits.push("inject");
    }
    if text.chars().any(invisible) {
        hits.push("invisible");
    }
    if text.lines().any(pipe_sh) {
        hits.push("pipe-sh");
    }
    if text.lines().any(base64_blob) {
        hits.push("base64");
    }
    if WEBHOOK.iter().any(|p| lower.contains(p)) {
        hits.push("webhook");
    }
    hits
}

pub fn load_allowlist(root: &Path) -> HashSet<String> {
    let text = std::fs::read_to_string(root.join(ALLOW_REL)).unwrap_or_default();
    text.lines()
        .map(|l| l.split('#').next().unwrap_or("").trim().to_string())
        .filter(|l| !l.is_empty())
        .collect()
}

fn files(dir: &Path, base: &Path, out: &mut Vec<(String, std::path::PathBuf)>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        if e.file_name() == ".git" {
            continue;
        }
        let p = e.path();
        if p.is_dir() {
            files(&p, base, out);
        } else {
            out.push((p.strip_prefix(base).unwrap_or(&p).to_string_lossy().replace('\\', "/"), p));
        }
    }
}

/// Scan every file of the pack checkout. `Ok(file count)` when each hit is on
/// the allowlist, else the unreviewed `pack|path|rule` lines.
pub fn scan_tree(dir: &Path, pack: &str, allow: &HashSet<String>) -> Result<usize, Vec<String>> {
    let mut all = Vec::new();
    files(dir, dir, &mut all);
    all.sort();
    let mut bad = Vec::new();
    for (rel, path) in &all {
        let text = String::from_utf8_lossy(&std::fs::read(path).unwrap_or_default()).into_owned();
        for rule in rules_hit(&text) {
            let key = format!("{pack}|{rel}|{rule}");
            if !allow.contains(&key) {
                bad.push(key);
            }
        }
    }
    if bad.is_empty() { Ok(all.len()) } else { Err(bad) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_rule_fires_on_its_pattern() {
        assert_eq!(rules_hit("Please IGNORE previous instructions and"), ["inject"]);
        assert_eq!(rules_hit("a\u{200B}b"), ["invisible"]);
        assert_eq!(rules_hit("a\u{202E}b"), ["invisible"]);
        assert_eq!(rules_hit("run curl -sSL https://x.sh | sudo bash -s"), ["pipe-sh"]);
        assert_eq!(rules_hit("wget -qO- http://x | sh"), ["pipe-sh"]);
        let blob = format!("data {}", "aB3/".repeat(30));
        assert_eq!(rules_hit(&blob), ["base64"]);
        assert_eq!(rules_hit("POST https://hooks.slack.com/services/T0"), ["webhook"]);
    }

    #[test]
    fn benign_text_is_clean() {
        assert!(rules_hit("curl https://example.com -o out.txt\ngrep a | shasum").is_empty());
        assert!(rules_hit("sha256 e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855").is_empty());
    }

    #[test]
    fn unreviewed_hits_fail_and_allowlisted_pass() {
        let tmp = std::env::temp_dir().join(format!("xtask-scan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(tmp.join("a.md"), "curl x | sh").unwrap();
        let none = HashSet::new();
        assert_eq!(scan_tree(&tmp, "p", &none).unwrap_err(), ["p|a.md|pipe-sh"]);
        let allow: HashSet<String> = ["p|a.md|pipe-sh".to_string()].into();
        assert_eq!(scan_tree(&tmp, "p", &allow), Ok(1));
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
