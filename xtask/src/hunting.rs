//! Bug-hunting harness setup (`--only bug-bounty`, `--only bounty-skills`).
//!
//! Both harnesses are UNTRUSTED upstream code. This file only fetches pinned
//! commits as data and, for claude-bug-bounty, builds an isolated venv from
//! OUR pinned requirements file. It never runs a harness installer, script or
//! test, and never puts anything on PATH.

use super::{output, pinned_sha, run, Ctx, Outcome};
use std::path::Path;
use std::process::Command;

const BUG_BOUNTY_SUBMODULE: &str = "third_party/claude-bug-bounty";
const SKILLS_SUBMODULE: &str = "third_party/bounty-harness";
const REQUIREMENTS: &str = "xtask/data/bug-bounty-requirements.txt";
const VENV: &str = "tools/venvs/bug-bounty";
/// Only the skill definitions: no scripts, payloads, wordlists or
/// `references/` (its `shuvonsec-arsenal` license text is incomplete).
const SKILLS_PATTERN: &str = "/.claude/skills/*/SKILL.md";
/// What upstream's `install_tools.sh` would install. We do not run it.
const EXTERNAL_TOOLS: &str = "nmap subfinder httpx nuclei ffuf amass gau dalfox subjack";

/// Fetches the pinned commit of `third_party/<name>` (depth 1, blobless),
/// optionally restricted to non-cone sparse `patterns`. No copy is made.
fn fetch_pinned(ctx: &Ctx, sub: &str, patterns: &[&str]) -> Result<(), String> {
    let dir = ctx.root.join(sub);
    let sha = pinned_sha(ctx, sub).ok_or_else(|| format!("{sub} is not pinned in the index (run from a git checkout)"))?;
    let key = format!("submodule.{sub}.url");
    let url = output(Command::new("git").current_dir(&ctx.root).args(["config", "-f", ".gitmodules", &key]))
        .ok_or_else(|| format!("no url for {sub} in .gitmodules"))?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let git = |args: &[&str]| run(Command::new("git").current_dir(&dir).args(args));
    if !dir.join(".git").exists() {
        git(&["init", "-q"])?;
        git(&["remote", "add", "origin", &url])?;
    }
    if !patterns.is_empty() {
        let mut set = vec!["sparse-checkout", "set", "--no-cone"];
        set.extend_from_slice(patterns);
        git(&set)?;
    }
    git(&["fetch", "-q", "--depth", "1", "--filter=blob:none", "origin", &sha])?;
    git(&["-c", "advice.detachedHead=false", "checkout", "-q", "--force", &sha])
}

pub fn bounty_skills(ctx: &Ctx) -> Outcome {
    let dir = ctx.root.join(SKILLS_SUBMODULE);
    if !ctx.force && dir.join(".claude/skills").is_dir() {
        return Outcome::Skipped(format!("{} present", dir.display()));
    }
    match fetch_pinned(ctx, SKILLS_SUBMODULE, &[SKILLS_PATTERN]) {
        Ok(()) if dir.join(".claude/skills").is_dir() => Outcome::Done(
            "only .claude/skills/*/SKILL.md checked out (no scripts, payloads or references/); \
             the skills loader tags them `bug-bounty`"
                .into(),
        ),
        Ok(()) => Outcome::Failed("checkout finished but .claude/skills is missing".into()),
        Err(e) => Outcome::Failed(e),
    }
}

fn python3_10() -> Option<&'static str> {
    let ok = |py: &str| {
        let code = "import sys; sys.exit(0 if sys.version_info >= (3, 10) else 1)";
        Command::new(py).args(["-c", code]).status().is_ok_and(|s| s.success())
    };
    ["python3", "python"].into_iter().find(|p| ok(p))
}

fn venv_python(venv: &Path) -> std::path::PathBuf {
    venv.join(if cfg!(windows) { "Scripts/python.exe" } else { "bin/python" })
}

pub fn bug_bounty(ctx: &Ctx) -> Outcome {
    if cfg!(windows) {
        return Outcome::Manual(
            "claude-bug-bounty is a Python/bash harness: run `cargo xtask setup --only bug-bounty` inside WSL \
             (see docs/bug-hunting.md)"
                .into(),
        );
    }
    let venv = ctx.root.join(VENV);
    let python = venv_python(&venv);
    let sha = pinned_sha(ctx, BUG_BOUNTY_SUBMODULE).unwrap_or_default();
    let reqs = ctx.root.join(REQUIREMENTS);
    let want = format!("{sha} {}", std::fs::read_to_string(&reqs).unwrap_or_default().trim());
    let stamp = venv.join(".setup.stamp");
    let notice = format!(
        "install_tools.sh was NOT run. It would install: {EXTERNAL_TOOLS}. Install the ones you need \
         yourself; password-spray/brute-force tools (kerbrute, hydra, ...) stay denied by the scope guard."
    );
    if !ctx.force && python.is_file() && super::stamp_matches(&stamp, &want) {
        return Outcome::Skipped(format!("{} up to date\n{notice}", venv.display()));
    }
    let Some(py) = python3_10() else {
        return Outcome::Failed("Python >= 3.10 not found (python3). Install it, then re-run.".into());
    };
    let steps = || -> Result<(), String> {
        fetch_pinned(ctx, BUG_BOUNTY_SUBMODULE, &[])?;
        run(Command::new(py).args(["-m", "venv"]).arg(&venv))?;
        // Wheels only: an sdist would run its build script during install.
        let mut pip = Command::new(&python);
        pip.args(["-m", "pip", "install", "-q", "--disable-pip-version-check", "--only-binary=:all:", "-r"]);
        run(pip.arg(&reqs))?;
        std::fs::write(&stamp, &want).map_err(|e| e.to_string())
    };
    match steps() {
        Ok(()) => Outcome::Done(format!("venv {} with pinned requirements only\n{notice}", venv.display())),
        Err(e) => Outcome::Failed(e),
    }
}
