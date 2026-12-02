//! `cargo xtask setup [--only <dep>[,<dep>]] [--target <os/arch>] [--force]`
//! Also: `package`, `msi` (release packaging), `tgrep`, `reduce-trace`,
//! `mojo-fork` (see `release.rs`, `tools.rs`).
//!
//! `setup` builds or fetches every external dependency for the host OS. Sources are the
//! pinned submodules under `third_party/` (see `docs/third-party.md`). Safe to
//! re-run: finished steps are skipped unless `--force`.

use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::Command;

mod bounty_kb;
mod extension;
mod hunting;
mod kb_check;
mod pack_data;
mod pack_scan;
mod packs;
mod preview_dmg;
mod release;
mod skills_lock;
mod tools;

const DEPS: &[&str] = &["go-ios", "hermes-skills", "wda", "ripgrep", "rust-analyzer", "bug-bounty", "bounty-skills", "cyber-skills", "bounty-kb", "bounty-kb-optin"];

/// Never part of a plain `setup`: only runs when named in `--only`.
const OPT_IN_DEPS: &[&str] = &["bounty-kb-optin"];

fn select(only: &[String]) -> Vec<&'static str> {
    let wanted = |d: &&str| if only.is_empty() { !OPT_IN_DEPS.contains(d) } else { only.iter().any(|o| o == d) };
    DEPS.iter().copied().filter(wanted).collect()
}

/// Pinned ripgrep release (sha256 as published by the release, verified here).
const RG_VERSION: &str = "16.0.0";
const RG_ASSETS: &[(&str, &str, &str)] = &[
    ("macos-aarch64", "aarch64-apple-darwin.tar.gz", "5a145656d5067144001bfce6648767fd3254599aa736f1ffdb7fb907760b8ca1"),
    ("macos-x86_64", "x86_64-apple-darwin.tar.gz", "aa9183b0e0bfac03c5818895ad18b75001c402d230063898abfe5a58cd413caa"),
    ("linux-x86_64", "x86_64-unknown-linux-musl.tar.gz", "54268ab4643c00a290a29b0086066d64b3f56236dd805ec64629a86f9bd29fd0"),
    ("linux-aarch64", "aarch64-unknown-linux-gnu.tar.gz", "0b0bddcfaf42be1f3c56bf929d70defd1a2d96f2577aecbd7029a3734ddb4740"),
    ("windows-x86_64", "x86_64-pc-windows-msvc.zip", "f418ae83e63046a94a7b5f3a44bf3a169f66e689164856ecee02547131c73931"),
    ("windows-aarch64", "aarch64-pc-windows-msvc.zip", "3302ede09745d33ca2b287bf3c6434c54cb35c3b408a7d3a265939961add5a1a"),
];

enum Outcome {
    Done(String),
    Skipped(String),
    /// Needs a human step (not an error): wrong OS, missing credentials.
    Manual(String),
    Failed(String),
}

struct Ctx {
    root: PathBuf,
    force: bool,
    /// Go-style `os/arch` for go-ios; defaults to the host.
    target: Option<(String, String)>,
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rest = args.get(1..).unwrap_or_default();
    match args.first().map(String::as_str) {
        Some("setup") => {}
        Some("package") => return release::package(rest),
        Some("preview-dmg") => return preview_dmg::package(rest),
        Some("msi") => return release::msi(),
        Some("pack-extension") => return extension::pack_extension(&repo_root(), rest),
        Some("tgrep") => return tools::tgrep(),
        Some("build-ls") => return tools::build_ls(),
        Some("reduce-trace") => return tools::reduce_trace(rest),
        Some("mojo-fork") => return tools::mojo_fork(rest),
        _ => {
            eprintln!(
                "usage: cargo xtask setup [--only <dep>[,<dep>]] [--target <os/arch>] [--force]\n       cargo xtask package [--skip-build] [--stage-only] | preview-dmg | msi | pack-extension <dir> | tgrep | build-ls | reduce-trace <file> | mojo-fork [--sync]\ndeps: {}",
                DEPS.join(", ")
            );
            std::process::exit(2);
        }
    }
    let (mut only, mut force, mut target) = (Vec::<String>::new(), false, None);
    let mut it = args.iter().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--force" => force = true,
            "--only" => only.extend(it.next().map(|v| v.split(',').map(str::to_string).collect::<Vec<_>>()).unwrap_or_default()),
            "--target" => target = it.next().and_then(|t| parse_target(t)),
            other => fail(&format!("unknown argument `{other}`")),
        }
    }
    if let Some(bad) = only.iter().find(|d| !DEPS.contains(&d.as_str())) {
        fail(&format!("unknown dependency `{bad}` (known: {})", DEPS.join(", ")));
    }
    let ctx = Ctx { root: repo_root(), force, target };
    let selected = select(&only);

    let mut results = Vec::new();
    for (i, dep) in selected.iter().enumerate() {
        println!("[{}/{}] {dep} ...", i + 1, selected.len());
        let out = match *dep {
            "go-ios" => go_ios(&ctx),
            "hermes-skills" => skills_lock::with_lock(&ctx, "hermes-agent", &["skills", "optional-skills"], hermes_skills(&ctx)),
            "wda" => wda(&ctx),
            "ripgrep" => ripgrep(&ctx),
            "bug-bounty" => hunting::bug_bounty(&ctx),
            "bounty-skills" => skills_lock::with_lock(&ctx, "bounty-harness", &[".claude/skills"], hunting::bounty_skills(&ctx)),
            "cyber-skills" => packs::setup(&ctx),
            "bounty-kb" => bounty_kb::setup(&ctx),
            "bounty-kb-optin" => bounty_kb::setup_optin(&ctx),
            _ => rust_analyzer(),
        };
        let (tag, msg) = match &out {
            Outcome::Done(m) => ("ok", m),
            Outcome::Skipped(m) => ("skip", m),
            Outcome::Manual(m) => ("manual", m),
            Outcome::Failed(m) => ("FAILED", m),
        };
        println!("      {tag}: {msg}");
        results.push((*dep, out));
    }

    println!("\n{:<15} {:<8} detail", "dependency", "status");
    for (dep, out) in &results {
        let (tag, msg) = match out {
            Outcome::Done(m) => ("ok", m),
            Outcome::Skipped(m) => ("up-to-date", m),
            Outcome::Manual(m) => ("manual", m),
            Outcome::Failed(m) => ("FAILED", m),
        };
        println!("{dep:<15} {tag:<10} {}", msg.lines().next().unwrap_or(""));
    }
    if results.iter().any(|(_, o)| matches!(o, Outcome::Failed(_))) {
        std::process::exit(1);
    }
}

fn fail(msg: &str) -> ! {
    eprintln!("error: {msg}");
    std::process::exit(2);
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("xtask lives in <repo>/xtask").to_path_buf()
}

fn host_os() -> &'static str {
    match std::env::consts::OS {
        "macos" => "darwin",
        o => o, // "linux" | "windows"
    }
}

fn host_arch() -> &'static str {
    match std::env::consts::ARCH {
        "aarch64" => "arm64",
        "x86_64" => "amd64",
        a => a,
    }
}

/// `linux/arm64` or a Rust triple such as `aarch64-apple-darwin`.
fn parse_target(t: &str) -> Option<(String, String)> {
    if let Some((os, arch)) = t.split_once('/') {
        return Some((os.into(), arch.into()));
    }
    let arch = if t.starts_with("aarch64") { "arm64" } else if t.starts_with("x86_64") { "amd64" } else { fail(&format!("cannot parse --target `{t}`; use os/arch, e.g. linux/arm64")) };
    let os = if t.contains("apple") { "darwin" } else if t.contains("windows") { "windows" } else { "linux" };
    Some((os.into(), arch.into()))
}

// ---------- helpers ----------

fn run(cmd: &mut Command) -> Result<(), String> {
    let desc = format!("{cmd:?}");
    match cmd.status() {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(format!("{desc} exited with {s}")),
        Err(e) => Err(format!("could not run {desc}: {e}")),
    }
}

fn output(cmd: &mut Command) -> Option<String> {
    let o = cmd.output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

fn on_path(tool: &str) -> bool {
    Command::new(tool).arg("--version").output().is_ok()
}

/// The commit the superproject pins for a submodule path.
fn pinned_sha(ctx: &Ctx, sub: &str) -> Option<String> {
    let out = output(Command::new("git").current_dir(&ctx.root).args(["ls-files", "-s", sub]))?;
    out.split_whitespace().nth(1).map(str::to_string)
}

/// Make sure `third_party/<name>` is checked out at its pinned commit.
fn ensure_submodule(ctx: &Ctx, name: &str, marker: &str) -> Result<PathBuf, String> {
    let rel = format!("third_party/{name}");
    let dir = ctx.root.join(&rel);
    if dir.join(marker).exists() {
        return Ok(dir);
    }
    println!("      fetching submodule {rel} (shallow)");
    run(Command::new("git").current_dir(&ctx.root).args(["submodule", "update", "--init", "--depth", "1", &rel]))
        .map_err(|e| format!("{e}\nIs this a git checkout? Run `git clone --recursive`, or `git submodule update --init {rel}`."))?;
    if dir.join(marker).exists() { Ok(dir) } else { Err(format!("{rel} is empty after `git submodule update`")) }
}

fn stamp_matches(path: &Path, want: &str) -> bool {
    std::fs::read_to_string(path).map(|s| s.trim() == want).unwrap_or(false)
}

fn exe(name: &str, os: &str) -> String {
    if os == "windows" { format!("{name}.exe") } else { name.to_string() }
}

// ---------- go-ios ----------

fn go_ios(ctx: &Ctx) -> Outcome {
    let (os, arch) = ctx.target.clone().unwrap_or((host_os().into(), host_arch().into()));
    let cross = (os.as_str(), arch.as_str()) != (host_os(), host_arch());
    let out_dir = if cross { ctx.root.join("tools/bin").join(format!("{os}-{arch}")) } else { ctx.root.join("tools/bin") };
    let out = out_dir.join(exe("ios", &os));
    let sha = pinned_sha(ctx, "third_party/go-ios").unwrap_or_default();
    let stamp = out_dir.join(".go-ios.stamp");
    let want = format!("{sha} {os}/{arch}");
    if !ctx.force && out.is_file() && stamp_matches(&stamp, &want) {
        return Outcome::Skipped(format!("{} (pinned {})", out.display(), &sha[..sha.len().min(10)]));
    }
    if Command::new("go").arg("version").output().is_err() {
        return Outcome::Failed(
            "Go toolchain not found (needed to build go-ios). Install it, then re-run:\n  macOS: brew install go\n  Windows: winget install GoLang.Go\n  Linux: your package manager, or https://go.dev/dl/".into(),
        );
    }
    let src = match ensure_submodule(ctx, "go-ios", "go.mod") {
        Ok(d) => d,
        Err(e) => return Outcome::Failed(e),
    };
    if let Err(e) = std::fs::create_dir_all(&out_dir) {
        return Outcome::Failed(e.to_string());
    }
    let mut cmd = Command::new("go");
    cmd.current_dir(&src).env("GOOS", &os).env("GOARCH", &arch).env("CGO_ENABLED", "0")
        .args(["build", "-ldflags=-s -w", "-o"]).arg(&out).arg(".");
    match run(&mut cmd) {
        Ok(()) => {
            let _ = std::fs::write(&stamp, &want);
            Outcome::Done(format!("built {} for {os}/{arch}", out.display()))
        }
        Err(e) => Outcome::Failed(e),
    }
}

// ---------- hermes skills ----------

/// Only `skills/` and `optional-skills/` are used; upstream history is ~1.5 GB,
/// so fetch one commit, blobless, sparse. No copy: the engine reads the checkout.
fn hermes_skills(ctx: &Ctx) -> Outcome {
    let dir = ctx.root.join("third_party/hermes-agent");
    if !ctx.force && dir.join("skills").is_dir() && dir.join("optional-skills").is_dir() {
        return Outcome::Skipped(format!("{} present", dir.display()));
    }
    let Some(sha) = pinned_sha(ctx, "third_party/hermes-agent") else {
        return Outcome::Failed("third_party/hermes-agent is not pinned in the index (run from a git checkout)".into());
    };
    let url = output(Command::new("git").current_dir(&ctx.root).args(["config", "-f", ".gitmodules", "submodule.third_party/hermes-agent.url"]));
    let Some(url) = url else { return Outcome::Failed("no hermes-agent url in .gitmodules".into()) };
    let steps = || -> Result<(), String> {
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let git = |args: &[&str]| run(Command::new("git").current_dir(&dir).args(args));
        if !dir.join(".git").exists() {
            git(&["init", "-q"])?;
            git(&["remote", "add", "origin", &url])?;
        }
        git(&["sparse-checkout", "set", "skills", "optional-skills"])?;
        git(&["fetch", "-q", "--depth", "1", "--filter=blob:none", "origin", &sha])?;
        git(&["-c", "advice.detachedHead=false", "checkout", "-q", "--force", &sha])
    };
    match steps() {
        Ok(()) if dir.join("skills").is_dir() => Outcome::Done(format!("skills/ + optional-skills/ at {}", &sha[..10])),
        Ok(()) => Outcome::Failed("checkout finished but skills/ is missing".into()),
        Err(e) => Outcome::Failed(e),
    }
}

// ---------- WebDriverAgent ----------

fn wda(ctx: &Ctx) -> Outcome {
    let out = ctx.root.join("tools/bin/WebDriverAgentRunner-Runner.app");
    if !ctx.force && out.exists() {
        return Outcome::Skipped(format!("{} present", out.display()));
    }
    if std::env::consts::OS != "macos" {
        return Outcome::Manual(
            "WDA must be built and signed on a Mac once (`cargo xtask setup --only wda` there with WDA_TEAM_ID set).\n\
             Copy the resulting WebDriverAgentRunner-Runner.app/.ipa here and point the IDE at it with WDA_PATH=<path>, or place it in tools/bin/.".into(),
        );
    }
    let Some(team) = std::env::var("WDA_TEAM_ID").ok().filter(|t| !t.trim().is_empty()) else {
        return Outcome::Manual("set WDA_TEAM_ID=<your Apple Developer Team ID> (optionally WDA_BUNDLE_ID=<unique id>) and re-run".into());
    };
    if Command::new("xcodebuild").arg("-version").output().is_err() {
        return Outcome::Failed("xcodebuild not found. Install Xcode and run `xcode-select -s /Applications/Xcode.app`.".into());
    }
    let src = match ensure_submodule(ctx, "WebDriverAgent", "WebDriverAgent.xcodeproj") {
        Ok(d) => d,
        Err(e) => return Outcome::Failed(e),
    };
    let derived = ctx.root.join("tools/build/wda");
    let mut cmd = Command::new("xcodebuild");
    cmd.current_dir(&src)
        .args(["build-for-testing", "-project", "WebDriverAgent.xcodeproj", "-scheme", "WebDriverAgentRunner"])
        .args(["-destination", "generic/platform=iOS", "-allowProvisioningUpdates", "-derivedDataPath"])
        .arg(&derived)
        .arg(format!("DEVELOPMENT_TEAM={team}"))
        .arg("CODE_SIGN_IDENTITY=Apple Development");
    if let Ok(id) = std::env::var("WDA_BUNDLE_ID") {
        cmd.arg(format!("PRODUCT_BUNDLE_IDENTIFIER={id}"));
    }
    if let Err(e) = run(&mut cmd) {
        return Outcome::Failed(e);
    }
    let built = derived.join("Build/Products/Debug-iphoneos/WebDriverAgentRunner-Runner.app");
    if !built.exists() {
        return Outcome::Failed(format!("xcodebuild succeeded but {} is missing", built.display()));
    }
    let _ = std::fs::remove_dir_all(&out);
    match run(Command::new("cp").arg("-R").arg(&built).arg(&out)) {
        Ok(()) => Outcome::Done(format!("signed runner at {}", out.display())),
        Err(e) => Outcome::Failed(e),
    }
}

// ---------- ripgrep (pinned release asset, sha256-verified) ----------

fn ripgrep(ctx: &Ctx) -> Outcome {
    let key = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
    let Some((_, suffix, want_sha)) = RG_ASSETS.iter().find(|(k, _, _)| *k == key) else {
        return Outcome::Manual(format!("no pinned ripgrep for {key}; install `rg` on PATH"));
    };
    let dest_dir = ctx.root.join("crates/engine/bundles/ripgrep");
    let dest = dest_dir.join(exe("rg", std::env::consts::OS));
    if !ctx.force && dest.is_file() {
        return Outcome::Skipped(format!("{} present", dest.display()));
    }
    let tmp = ctx.root.join("tools/build/ripgrep");
    let _ = std::fs::remove_dir_all(&tmp);
    if let Err(e) = std::fs::create_dir_all(&tmp).and_then(|_| std::fs::create_dir_all(&dest_dir)) {
        return Outcome::Failed(e.to_string());
    }
    let name = format!("ripgrep-{RG_VERSION}-{suffix}");
    let archive = tmp.join(&name);
    let url = format!("https://github.com/BurntSushi/ripgrep/releases/download/{RG_VERSION}/{name}");
    if let Err(e) = run(Command::new("curl").args(["-fsSL", "--retry", "3", "-o"]).arg(&archive).arg(&url)) {
        return Outcome::Failed(format!("{e}\n(curl is required; it ships with Windows 10+, macOS and most Linux)"));
    }
    let got = match std::fs::read(&archive) {
        Ok(b) => hex(&Sha256::digest(&b)),
        Err(e) => return Outcome::Failed(e.to_string()),
    };
    if got != *want_sha {
        return Outcome::Failed(format!("sha256 mismatch for {name}: got {got}, pinned {want_sha}"));
    }
    // `tar` (bsdtar on Windows 10+) extracts both .tar.gz and .zip.
    if let Err(e) = run(Command::new("tar").arg("-xf").arg(&archive).arg("-C").arg(&tmp)) {
        return Outcome::Failed(e);
    }
    let inner = tmp.join(name.trim_end_matches(".tar.gz").trim_end_matches(".zip")).join(exe("rg", std::env::consts::OS));
    let inner = if inner.is_file() { inner } else { tmp.join(exe("rg", std::env::consts::OS)) };
    if let Err(e) = std::fs::copy(&inner, &dest) {
        return Outcome::Failed(format!("copy {}: {e}", inner.display()));
    }
    let _ = std::fs::remove_dir_all(&tmp);
    Outcome::Done(format!("ripgrep {RG_VERSION} (sha256 verified) -> {}", dest.display()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

// ---------- rust-analyzer (via rustup) ----------

fn rust_analyzer() -> Outcome {
    if output(Command::new("rust-analyzer").arg("--version")).is_some() {
        return Outcome::Skipped("rust-analyzer already runs".into());
    }
    if !on_path("rustup") {
        return Outcome::Manual("rustup not found; install rust-analyzer from your package manager or https://rustup.rs".into());
    }
    match run(Command::new("rustup").args(["component", "add", "rust-analyzer"])) {
        Ok(()) => Outcome::Done("rustup component add rust-analyzer".into()),
        Err(e) => Outcome::Failed(e),
    }
}
