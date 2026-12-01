//! Cybersecurity skill packs (`--only cyber-skills`): nine pinned, sparse,
//! text-only submodules read in place by the skills loader.
//!
//! Every pack is UNTRUSTED upstream content. Setup fetches one pinned commit
//! (depth 1, blobless) with a non-cone sparse set of `*.md` globs plus negated
//! excludes, so excluded paths are never checked out. After the checkout it
//! (1) verifies the tree really contains only allowed files, (2) re-scans the
//! text (`pack_scan`) and fails on any hit that is not on the reviewed
//! allowlist, and only then (3) records the content hash in
//! `third_party/skills.lock`. The lock covers the whole checkout (`.`), which
//! by construction holds only the included files plus the licence text.

use super::pack_data::{CLAUDE_RED_EXCLUDE, MUKUL_ALLOW, MUKUL_EXCLUDE_FILES, TOB_PLUGINS};
use super::{output, pinned_sha, pack_scan, run, skills_lock, Ctx, Outcome};
use std::path::Path;
use std::process::Command;

pub struct Pack {
    /// Directory name under `third_party/` (also the lock key).
    pub name: &'static str,
    /// gitignore-style non-cone sparse patterns (includes first, `!` excludes last).
    pub patterns: Vec<String>,
    /// Directories (relative, no slashes at the ends) that must be absent after checkout.
    pub absent: Vec<String>,
}

fn md_dirs(dirs: &[&str]) -> Vec<String> {
    dirs.iter().map(|d| format!("/{d}/**/*.md")).collect()
}

fn excludes(dirs: &[&str]) -> Vec<String> {
    dirs.iter().map(|d| format!("!/{}/**", d.trim_matches('/'))).collect()
}

fn build(name: &'static str, include: Vec<String>, exclude: &[&str]) -> Pack {
    let mut patterns = include;
    patterns.push("/LICENSE".into());
    patterns.extend(excludes(exclude));
    let absent = exclude.iter().map(|d| d.trim_matches('/').to_string()).collect();
    Pack { name, patterns, absent }
}

/// The nine packs, in lock order.
pub fn all() -> Vec<Pack> {
    let tob: Vec<String> = TOB_PLUGINS.iter().map(|p| format!("/plugins/{p}/skills/**/*.md")).collect();
    let mut mukul: Vec<String> = Vec::new();
    for n in MUKUL_ALLOW {
        mukul.push(format!("/skills/{n}/SKILL.md"));
        mukul.push(format!("/skills/{n}/references/*.md"));
    }
    let mut mukul_pack = build("mukul975-skills", mukul, &[]);
    for f in MUKUL_EXCLUDE_FILES {
        mukul_pack.patterns.push(format!("!/{f}"));
        mukul_pack.absent.push((*f).to_string());
    }
    let sec = "secskills-offense/skills";
    vec![
        build(
            "secskills",
            md_dirs(&["secskills-core/skills", "secskills-defense/skills", "secskills-offense/skills"]),
            // Illustrative `curl | sh` lines: skipped, not stripped.
            &[
                &format!("{sec}/escalating-linux-privileges"),
                &format!("{sec}/transferring-files"),
                &format!("{sec}/exploiting-web3-smart-contracts"),
            ],
        ),
        build("umbra-blue", md_dirs(&["Skills"]), &[]),
        build("trailofbits-skills", tob, &[]),
        build("briiirussell-skills", md_dirs(&["skills"]), &["skills/personal-opsec", "skills/security-comms"]),
        build("unitone-skills", md_dirs(&["skills"]), &[]),
        build(
            "bug-hunting",
            {
                let mut v = md_dirs(&["ai-llm", "api", "cloud-identity", "methodology", "mobile", "recon", "web"]);
                v.push("/SKILL.md".into());
                v
            },
            &[],
        ),
        build("threat-modeling-skills", md_dirs(&["markdown"]), &[]),
        build("claude-red", md_dirs(&["Skills"]), CLAUDE_RED_EXCLUDE),
        mukul_pack,
    ]
}

/// Path components that must never appear in a checked-out pack tree.
const DENY_COMPONENTS: &[&str] = &[
    "scripts", "hooks", "evals", "tests", "tools", "assets", "adapters", "agents", "roles", ".claude", ".github",
    ".mcp.json", "node_modules",
];

/// The checkout holds only `*.md` plus top-level `LICENSE`, no denied
/// component, and none of the declared excludes. A failure means the sparse
/// patterns did not do their job (or git changed behaviour): setup stops.
pub fn verify_tree(dir: &Path, pack: &Pack) -> Result<usize, String> {
    let mut files = Vec::new();
    walk(dir, dir, &mut files)?;
    let mut md = 0;
    for rel in &files {
        let top_license = rel == "LICENSE";
        if !top_license && !rel.ends_with(".md") {
            return Err(format!("{}: unexpected non-markdown file {rel}", pack.name));
        }
        if let Some(c) = rel.split('/').find(|c| DENY_COMPONENTS.contains(c)) {
            return Err(format!("{}: denied path component `{c}` in {rel}", pack.name));
        }
        for a in &pack.absent {
            if rel == a || rel.starts_with(&format!("{a}/")) {
                return Err(format!("{}: excluded path was checked out: {rel}", pack.name));
            }
        }
        if rel.ends_with("SKILL.md") {
            md += 1;
        }
    }
    Ok(md)
}

fn walk(base: &Path, dir: &Path, out: &mut Vec<String>) -> Result<(), String> {
    for e in std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let e = e.map_err(|e| e.to_string())?;
        if e.file_name() == ".git" {
            continue;
        }
        let ft = e.file_type().map_err(|e| e.to_string())?;
        if ft.is_symlink() {
            return Err(format!("symlink in pack tree: {}", e.path().display()));
        }
        if ft.is_dir() {
            walk(base, &e.path(), out)?;
        } else {
            let rel = e.path().strip_prefix(base).unwrap_or(&e.path()).to_string_lossy().replace('\\', "/");
            out.push(rel);
        }
    }
    Ok(())
}

fn fetch(ctx: &Ctx, pack: &Pack) -> Result<(), String> {
    let sub = format!("third_party/{}", pack.name);
    let dir = ctx.root.join(&sub);
    let sha = pinned_sha(ctx, &sub).ok_or_else(|| format!("{sub} is not pinned in the index (run from a git checkout)"))?;
    let key = format!("submodule.{sub}.url");
    let url = output(Command::new("git").current_dir(&ctx.root).args(["config", "-f", ".gitmodules", &key]))
        .ok_or_else(|| format!("no url for {sub} in .gitmodules"))?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let git = |args: &[&str]| run(Command::new("git").current_dir(&dir).args(args));
    if !dir.join(".git").exists() {
        git(&["init", "-q"])?;
        git(&["remote", "add", "origin", &url])?;
    }
    let mut set = vec!["sparse-checkout", "set", "--no-cone"];
    set.extend(pack.patterns.iter().map(String::as_str));
    git(&set)?;
    git(&["fetch", "-q", "--depth", "1", "--filter=blob:none", "origin", &sha])?;
    git(&["-c", "advice.detachedHead=false", "checkout", "-q", "--force", &sha])
}

fn setup_one(ctx: &Ctx, pack: &Pack) -> Outcome {
    let dir = ctx.root.join("third_party").join(pack.name);
    let present = dir.join("LICENSE").is_file();
    if ctx.force || !present {
        if let Err(e) = fetch(ctx, pack) {
            return Outcome::Failed(e);
        }
    }
    let skills = match verify_tree(&dir, pack) {
        Ok(n) => n,
        Err(e) => return Outcome::Failed(e),
    };
    let allow = pack_scan::load_allowlist(&ctx.root);
    match pack_scan::scan_tree(&dir, pack.name, &allow) {
        Ok(files) => Outcome::Done(format!("{skills} SKILL.md, {files} files scanned clean")),
        Err(hits) => Outcome::Failed(format!(
            "vetting scan found {} unreviewed hit(s) in {}; review them, then add reviewed ones to {}:\n{}",
            hits.len(),
            pack.name,
            pack_scan::ALLOW_REL,
            hits.join("\n")
        )),
    }
}

/// `--only cyber-skills`: fetch, verify, scan and lock every pack.
pub fn setup(ctx: &Ctx) -> Outcome {
    let (mut notes, mut failed) = (Vec::new(), Vec::new());
    for pack in all() {
        let o = setup_one(ctx, &pack);
        let o = skills_lock::with_lock(ctx, pack.name, &["."], o);
        match o {
            Outcome::Done(m) | Outcome::Skipped(m) => notes.push(format!("{}: {}", pack.name, m.lines().next().unwrap_or(""))),
            Outcome::Failed(m) | Outcome::Manual(m) => failed.push(format!("{}: {m}", pack.name)),
        }
    }
    if failed.is_empty() {
        Outcome::Done(notes.join("\n"))
    } else {
        Outcome::Failed(failed.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nine_packs_with_excludes_negated_after_includes() {
        let packs = all();
        assert_eq!(packs.len(), 9);
        let sec = packs.iter().find(|p| p.name == "secskills").unwrap();
        let last_inc = sec.patterns.iter().rposition(|p| !p.starts_with('!')).unwrap();
        let first_exc = sec.patterns.iter().position(|p| p.starts_with('!')).unwrap();
        assert!(last_inc < first_exc, "excludes must come last: {:?}", sec.patterns);
        assert_eq!(sec.absent.len(), 3);
        let red = packs.iter().find(|p| p.name == "claude-red").unwrap();
        assert_eq!(red.absent.len(), 8, "7 malware skills + wireless");
        assert!(red.patterns.iter().any(|p| p == "!/Skills/wireless/**"));
        let tob = packs.iter().find(|p| p.name == "trailofbits-skills").unwrap();
        assert!(tob.patterns.iter().all(|p| p == "/LICENSE" || p.starts_with("/plugins/") && p.ends_with("/skills/**/*.md")));
        assert_eq!(TOB_PLUGINS.len(), 26);
    }

    #[test]
    fn verify_tree_rejects_scripts_and_excluded_paths() {
        let tmp = std::env::temp_dir().join(format!("xtask-packs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("skills/a")).unwrap();
        std::fs::write(tmp.join("LICENSE"), "MIT").unwrap();
        std::fs::write(tmp.join("skills/a/SKILL.md"), "x").unwrap();
        let pack = Pack { name: "t", patterns: vec![], absent: vec!["skills/banned".into()] };
        assert_eq!(verify_tree(&tmp, &pack), Ok(1));

        std::fs::create_dir_all(tmp.join("skills/a/scripts")).unwrap();
        std::fs::write(tmp.join("skills/a/scripts/run.md"), "x").unwrap();
        assert!(verify_tree(&tmp, &pack).unwrap_err().contains("denied path component"));
        std::fs::remove_dir_all(tmp.join("skills/a/scripts")).unwrap();

        std::fs::write(tmp.join("skills/a/install.sh"), "x").unwrap();
        assert!(verify_tree(&tmp, &pack).unwrap_err().contains("non-markdown"));
        std::fs::remove_file(tmp.join("skills/a/install.sh")).unwrap();

        std::fs::create_dir_all(tmp.join("skills/banned")).unwrap();
        std::fs::write(tmp.join("skills/banned/SKILL.md"), "x").unwrap();
        assert!(verify_tree(&tmp, &pack).unwrap_err().contains("excluded path"));
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
