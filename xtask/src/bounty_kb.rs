//! Bounty knowledge base setup (`--only bounty-kb`, `--only bounty-kb-optin`).
//!
//! Plain pinned fetches (one commit, depth 1, blobless, non-cone sparse
//! Markdown) into the gitignored `third_party/bounty-kb/`. They are
//! deliberately NOT submodules: no `git submodule` command or recursive clone
//! can pull the opt-in sources, and nothing here is ever committed or packaged.
//! Pins, licences and the default packs' content hashes live in the committed
//! `third_party/bounty-kb.lock`, which the engine embeds. Opt-in hashes are
//! recorded on the user's machine in `third_party/bounty-kb/optin.lock`, so
//! fetching them never dirties the tree.

use super::{kb_check, output, run, skills_lock, Ctx, Outcome};
use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;

const LOCK_REL: &str = "third_party/bounty-kb.lock";
const KB_DIR: &str = "third_party/bounty-kb";
const OPTIN_LOCK: &str = "optin.lock";
const OPTIN_WARNING: &str =
    "OPT-IN content: fetched for your own local use only. It must never be committed, \
bundled in a release or installer, or redistributed. HackTricks is non-commercial (CC BY-NC 4.0); \
Galaxy-Bugbounty-Checklist has no licence, so all rights are reserved by its author.";

struct Source {
    name: String,
    repo: String,
    commit: String,
    license: String,
    attribution: String,
    patterns: Vec<String>,
}

fn read_json(path: &Path) -> Result<Value, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

fn write_json(path: &Path, value: &Value) -> Result<(), String> {
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())? + "\n";
    std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

/// The sources of one tier, in lock order.
fn sources(lock: &Value, optin: bool) -> Result<Vec<Source>, String> {
    let list = lock["sources"]
        .as_array()
        .ok_or("lock has no `sources` array")?;
    let text = |v: &Value, key: &str| {
        v[key]
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| format!("lock source without `{key}`"))
    };
    list.iter()
        .filter(|v| v["optin"].as_bool().unwrap_or(true) == optin)
        .map(|v| {
            let name = text(v, "name")?;
            if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
                return Err(format!("bad source name `{name}`"));
            }
            Ok(Source {
                repo: text(v, "repo")?,
                commit: text(v, "commit")?,
                license: text(v, "license")?,
                attribution: text(v, "attribution")?,
                patterns: v["patterns"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect(),
                name,
            })
        })
        .collect()
}

/// Includes from the lock, then excludes for anything agent tooling would read.
fn sparse_patterns(source: &Source) -> Vec<String> {
    let mut patterns = source.patterns.clone();
    patterns.extend(kb_check::DENY_FILES.iter().map(|f| format!("!{f}")));
    patterns.extend(kb_check::DENY_DIRS.iter().map(|d| format!("!**/{d}/**")));
    patterns
}

fn head_of(dir: &Path) -> Option<String> {
    // Only trust a repository rooted here: git would otherwise walk up to ours.
    if !dir.join(".git").is_dir() {
        return None;
    }
    output(
        Command::new("git")
            .current_dir(dir)
            .args(["rev-parse", "--verify", "-q", "HEAD"]),
    )
}

fn fetch(dir: &Path, source: &Source) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let git = |args: &[&str]| run(Command::new("git").current_dir(dir).args(args));
    if !dir.join(".git").exists() {
        git(&["init", "-q"])?;
        git(&[
            "remote",
            "add",
            "origin",
            &format!("https://github.com/{}.git", source.repo),
        ])?;
    }
    // The content hash must not depend on the host's line-ending settings.
    git(&["config", "core.autocrlf", "false"])?;
    git(&["config", "core.eol", "lf"])?;
    let patterns = sparse_patterns(source);
    let mut set = vec!["sparse-checkout", "set", "--no-cone"];
    set.extend(patterns.iter().map(String::as_str));
    git(&set)?;
    git(&[
        "fetch",
        "-q",
        "--depth",
        "1",
        "--filter=blob:none",
        "origin",
        &source.commit,
    ])?;
    git(&[
        "-c",
        "advice.detachedHead=false",
        "checkout",
        "-q",
        "--force",
        &source.commit,
    ])
}

/// Compare `got` with the recorded hash for this commit, or record it (first
/// use, or `--force` after a review).
fn check_hash(recorded: Option<&str>, got: &str, force: bool, name: &str) -> Result<(), String> {
    match recorded {
        Some(want) if want != got && !force => Err(format!(
            "{name}: content hash {got} does not match the recorded {want} for the same pinned commit: \
             the checkout was modified or upstream changed. Inspect it, then re-run with --force to accept."
        )),
        _ => Ok(()),
    }
}

fn record_default(root: &Path, source: &Source, sha256: &str, force: bool) -> Result<(), String> {
    let path = root.join(LOCK_REL);
    let mut lock = read_json(&path)?;
    let entry = lock["sources"]
        .as_array_mut()
        .and_then(|a| a.iter_mut().find(|v| v["name"] == json!(source.name)))
        .ok_or_else(|| format!("{} is not in {LOCK_REL}", source.name))?;
    check_hash(entry["sha256"].as_str(), sha256, force, &source.name)?;
    if entry["sha256"] != json!(sha256) {
        entry["sha256"] = json!(sha256);
        write_json(&path, &lock)?;
    }
    Ok(())
}

fn record_optin(root: &Path, source: &Source, sha256: &str, force: bool) -> Result<(), String> {
    let path = root.join(KB_DIR).join(OPTIN_LOCK);
    let mut receipt = if path.is_file() {
        read_json(&path)?
    } else {
        json!({})
    };
    let previous = &receipt[source.name.as_str()];
    let same_commit = previous["commit"] == json!(source.commit);
    check_hash(
        previous["sha256"].as_str().filter(|_| same_commit),
        sha256,
        force,
        &source.name,
    )?;
    receipt[source.name.as_str()] = json!({ "commit": source.commit, "sha256": sha256 });
    write_json(&path, &receipt)
}

fn setup_one(ctx: &Ctx, source: &Source, optin: bool) -> Result<String, String> {
    let dir = ctx.root.join(KB_DIR).join(&source.name);
    if ctx.force || head_of(&dir).as_deref() != Some(source.commit.as_str()) {
        fetch(&dir, source)?;
    }
    if head_of(&dir).as_deref() != Some(source.commit.as_str()) {
        return Err(format!(
            "{}: checkout is not at the pinned commit {}",
            source.name, source.commit
        ));
    }
    let stats = kb_check::verify_tree(&dir).map_err(|e| format!("{}: {e}", source.name))?;
    let sha256 = skills_lock::hash_roots(&dir, &["."])?;
    if optin {
        record_optin(&ctx.root, source, &sha256, ctx.force)?;
    } else {
        record_default(&ctx.root, source, &sha256, ctx.force)?;
    }
    Ok(format!(
        "{}: {} markdown files, {} KiB, commit {}, sha256 {}",
        source.name,
        stats.markdown,
        stats.bytes / 1024,
        &source.commit[..source.commit.len().min(12)],
        &sha256[..12]
    ))
}

fn setup_tier(ctx: &Ctx, optin: bool) -> Outcome {
    let list = match read_json(&ctx.root.join(LOCK_REL)).and_then(|lock| sources(&lock, optin)) {
        Ok(list) => list,
        Err(e) => return Outcome::Failed(e),
    };
    if optin {
        println!("      {OPTIN_WARNING}");
    }
    let (mut notes, mut failed) = (Vec::new(), Vec::new());
    for source in &list {
        println!(
            "      {} | license: {} | {}",
            source.repo, source.license, source.attribution
        );
        match setup_one(ctx, source, optin) {
            Ok(note) => notes.push(note),
            Err(e) => failed.push(e),
        }
    }
    if failed.is_empty() {
        Outcome::Done(format!(
            "{} source(s) ready under {KB_DIR}/ (local reference data, never shipped)\n{}",
            notes.len(),
            notes.join("\n")
        ))
    } else {
        Outcome::Failed(
            failed
                .into_iter()
                .chain(notes)
                .collect::<Vec<_>>()
                .join("\n"),
        )
    }
}

/// `--only bounty-kb`: the redistributable default packs.
pub fn setup(ctx: &Ctx) -> Outcome {
    setup_tier(ctx, false)
}

/// `--only bounty-kb-optin`: only ever runs when named explicitly.
pub fn setup_optin(ctx: &Ctx) -> Outcome {
    setup_tier(ctx, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo() -> std::path::PathBuf {
        super::super::repo_root()
    }

    fn names(optin: bool) -> Vec<String> {
        let lock = read_json(&repo().join(LOCK_REL)).unwrap();
        sources(&lock, optin)
            .unwrap()
            .into_iter()
            .map(|s| s.name)
            .collect()
    }

    #[test]
    fn non_commercial_and_unlicensed_sources_are_opt_in() {
        assert_eq!(
            names(false),
            [
                "payloads-all-the-things",
                "owasp-cheat-sheets",
                "edoverflow-bugbounty"
            ]
        );
        assert_eq!(names(true), ["hacktricks", "galaxy-checklist"]);
    }

    #[test]
    fn plain_setup_never_selects_the_opt_in_step() {
        let all = super::super::select(&[]);
        assert!(all.contains(&"bounty-kb"));
        assert!(!all.contains(&"bounty-kb-optin"));
        assert_eq!(
            super::super::select(&["bounty-kb-optin".to_string()]),
            ["bounty-kb-optin"]
        );
    }

    #[test]
    fn fetched_content_is_gitignored_and_sparse_excludes_come_last() {
        let ignore = std::fs::read_to_string(repo().join(".gitignore")).unwrap();
        assert!(
            ignore.lines().any(|l| l == format!("/{KB_DIR}/")),
            "{KB_DIR} must stay gitignored"
        );
        let lock = read_json(&repo().join(LOCK_REL)).unwrap();
        for source in sources(&lock, false)
            .unwrap()
            .iter()
            .chain(&sources(&lock, true).unwrap())
        {
            let patterns = sparse_patterns(source);
            let first_exclude = patterns.iter().position(|p| p.starts_with('!')).unwrap();
            assert!(
                patterns[first_exclude..].iter().all(|p| p.starts_with('!')),
                "{patterns:?}"
            );
            assert!(patterns[..first_exclude]
                .iter()
                .all(|p| p.to_ascii_lowercase().ends_with(".md") || p.contains("LICENSE")));
        }
    }

    #[test]
    fn a_changed_hash_for_the_same_commit_needs_force() {
        assert!(check_hash(None, "a", false, "s").is_ok());
        assert!(check_hash(Some("a"), "a", false, "s").is_ok());
        assert!(check_hash(Some("a"), "b", false, "s")
            .unwrap_err()
            .contains("--force"));
        assert!(check_hash(Some("a"), "b", true, "s").is_ok());
    }
}
