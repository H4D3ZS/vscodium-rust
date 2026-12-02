//! Small dev commands that used to be shell/Python scripts:
//! `cargo xtask tgrep`, `cargo xtask reduce-trace`, `cargo xtask mojo-fork`,
//! `cargo xtask build-ls`.

use crate::{fail, on_path, repo_root, run};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Build our tgrep fork from the submodule and stage it for the installer
/// (`crates/engine/bundles/tgrep/tgrep[.exe]`). `CLEAN=1` cleans first.
pub fn tgrep() {
    let root = repo_root();
    let src = root.join("third_party/tgrep");
    if !src.join("Cargo.toml").is_file() {
        fail("tgrep submodule missing; run `git submodule update --init tgrep`");
    }
    let r = (|| {
        if std::env::var("CLEAN").as_deref() == Ok("1") {
            run(Command::new("cargo").arg("clean").current_dir(&src))?;
        }
        run(Command::new("cargo").args(["build", "--release", "-p", "tgrep-cli"]).current_dir(&src))?;
        let name = if cfg!(windows) { "tgrep.exe" } else { "tgrep" };
        let built = src.join("target/release").join(name);
        let stage = root.join("crates/engine/bundles/tgrep");
        std::fs::create_dir_all(&stage).map_err(|e| e.to_string())?;
        let dest = stage.join(name);
        crate::staging::copy_for_release(&built, &dest).map_err(|e| format!("copy {}: {e}", built.display()))?;
        println!("OK: {}", dest.display());
        run(Command::new(&dest).arg("--version"))
    })();
    if let Err(e) = r {
        fail(&e);
    }
}

/// Workspace packages and their standalone Rust language-server binaries.
const NATIVE_LS: &[(&str, &str)] = &[
    ("ls-json", "vscodium-json-ls"),
    ("ls-yaml", "vscodium-yaml-ls"),
    ("ls-css", "vscodium-css-ls"),
    ("ls-html", "vscodium-html-ls"),
];

/// Build all native servers once for a host or release target. The compiler
/// message stream is authoritative even when Cargo changes its target directory.
pub(crate) fn build_ls_artifacts(
    root: &Path,
    target: Option<&str>,
) -> Result<Vec<(String, PathBuf)>, String> {
    let suffix = std::env::consts::EXE_SUFFIX;
    let mut cargo = Command::new("cargo");
    cargo
        .args(["build", "--locked", "--release", "--bins", "--message-format=json-render-diagnostics"])
        .current_dir(root)
        .env("CARGO_SHARED_DEPS", "0")
        .stderr(std::process::Stdio::inherit());
    for (package, _) in NATIVE_LS {
        cargo.args(["-p", package]);
    }
    if let Some(target) = target {
        cargo.args(["--target", target]);
    }
    let out = cargo.output().map_err(|e| format!("cargo: {e}"))?;
    if !out.status.success() {
        // Render compiler errors from Cargo's JSON message stream.
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            if let Ok(message) = serde_json::from_str::<Value>(line) {
                if let Some(rendered) = message["message"]["rendered"].as_str() {
                    eprint!("{rendered}");
                }
            }
        }
        return Err("cargo build failed for native language servers".into());
    }
    let messages = String::from_utf8_lossy(&out.stdout);
    NATIVE_LS.iter().map(|&(_, bin)| {
        let built = executable_of(&messages, bin)
            .ok_or_else(|| format!("no `{bin}` artifact reported by cargo"))?;
        Ok((format!("{bin}{suffix}"), PathBuf::from(built)))
    }).collect()
}

pub(crate) fn stage_native_ls(root: &Path) -> Result<(), String> {
    let artifacts = build_ls_artifacts(root, None)?;
    let stage = root.join("crates/engine/binaries/lsp");
    std::fs::create_dir_all(&stage).map_err(|e| e.to_string())?;
    for (name, built) in artifacts {
        let dest = stage.join(name);
        crate::staging::copy_for_release(&built, &dest)
            .map_err(|e| format!("copy {}: {e}", built.display()))?;
        println!("OK: {}", dest.display());
        run(Command::new(&dest).arg("--version").stdin(std::process::Stdio::null()))?;
    }
    Ok(())
}

/// `cargo xtask build-ls` stages the native servers next to the IDE's other bundled tools.
pub fn build_ls() {
    if let Err(e) = stage_native_ls(&repo_root()) {
        fail(&e);
    }
}

/// `executable` path of the `bin` target `name` in cargo's JSON message stream.
fn executable_of(messages: &str, name: &str) -> Option<String> {
    messages.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).find_map(|v| {
        let is_bin = v["reason"] == "compiler-artifact" && v["target"]["name"] == name && v["target"]["kind"].as_array()?.iter().any(|k| k == "bin");
        is_bin.then(|| v["executable"].as_str().map(String::from)).flatten()
    })
}

/// `cargo xtask reduce-trace <trace.jsonl> [--prefill-tps N] [--wh-per-mtok N] [--json]`
///
/// Folds the KV-cache proxy's compute trace (`KORTEX_COMPUTE_TRACE`, written by
/// `kortex_kvcache/trace.rs`) into the naive-vs-kortex prefill table:
///   naive  = sum(tokens_in)                        (re-prefill every turn)
///   kortex = sum(tokens_in - prefix_hit_tokens)    (restore what matched)
pub fn reduce_trace(args: &[String]) {
    let (mut path, mut tps, mut wh_per_mtok, mut as_json) = (None, 120.0_f64, 25.0_f64, false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--json" => as_json = true,
            "--prefill-tps" => tps = it.next().and_then(|v| v.parse().ok()).unwrap_or_else(|| fail("--prefill-tps needs a number")),
            "--wh-per-mtok" => wh_per_mtok = it.next().and_then(|v| v.parse().ok()).unwrap_or_else(|| fail("--wh-per-mtok needs a number")),
            p if !p.starts_with("--") => path = Some(p.to_string()),
            o => fail(&format!("unknown argument `{o}`")),
        }
    }
    let Some(path) = path else { fail("usage: cargo xtask reduce-trace <trace.jsonl> [--prefill-tps N] [--wh-per-mtok N] [--json]") };
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| fail(&format!("{path}: {e}")));
    // (tokens_in, prefix_hit_tokens, cache_hit)
    let rows: Vec<(u64, u64, bool)> = text
        .lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
        .filter_map(|(n, l)| match serde_json::from_str::<Value>(l) {
            Ok(v) => {
                let t = v["tokens_in"].as_u64()?;
                let hit = v["prefix_hit_tokens"].as_u64().unwrap_or(0);
                Some((t, hit, v["cache_hit"].as_bool().unwrap_or(hit > 0)))
            }
            Err(_) => {
                eprintln!("warn: {path}:{}: skipping unparseable line", n + 1);
                None
            }
        })
        .collect();
    if rows.is_empty() {
        fail(&format!("no usable records in {path}"));
    }
    let naive: u64 = rows.iter().map(|r| r.0).sum();
    let kortex: u64 = rows.iter().map(|r| r.0.saturating_sub(r.1)).sum();
    let saved = naive - kortex;
    let factor = naive as f64 / kortex.max(1) as f64;
    let hits = rows.iter().filter(|r| r.2).count();
    let secs = |t: u64| t as f64 / tps;
    let wh = |t: u64| t as f64 / 1e6 * wh_per_mtok;
    let r1 = |x: f64| (x * 10.0).round() / 10.0;
    if as_json {
        let out = json!({
            "turns": rows.len(), "cache_hits": hits,
            "naive_prefill_tokens": naive, "kortex_prefill_tokens": kortex, "tokens_saved": saved,
            "cost_factor": r1(factor),
            "naive_prefill_seconds": r1(secs(naive)), "kortex_prefill_seconds": r1(secs(kortex)),
            "naive_wh": wh(naive), "kortex_wh": wh(kortex), "source": path,
        });
        println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
        return;
    }
    println!("live trace: {path}  |  {} requests, {hits} cache hits  |  prefill {tps:.0} tok/s\n", rows.len());
    println!("{:>4} {:>10} {:>9} {:>10} {:>7}", "req", "tokens_in", "restored", "prefilled", "ratio");
    println!("{}", "-".repeat(46));
    for (i, (t, hit, _)) in rows.iter().enumerate() {
        let pre = t.saturating_sub(*hit);
        println!("{:>4} {t:>10} {hit:>9} {pre:>10} {:>6.1}x", i + 1, *t as f64 / pre.max(1) as f64);
    }
    println!("{}", "-".repeat(46));
    println!("{:>4} {naive:>10} {saved:>9} {kortex:>10} {factor:>6.1}x\n", "TOT");
    println!("  prefill wall time : {:8.1} s  ->  {:7.1} s   ({:.0} s saved)", secs(naive), secs(kortex), secs(saved));
    println!("  prefill energy    : {:8.2} Wh ->  {:7.2} Wh   ({:.2} Wh saved)", wh(naive), wh(kortex), wh(saved));
    println!("\n  {factor:.1}x less prefill compute over this session -- measured, not modelled.");
}

fn git(dir: &Path, args: &[&str]) -> Result<(), String> {
    run(Command::new("git").current_dir(dir).args(args))
}

/// `cargo xtask mojo-fork [--sync]`: check out the Modular/Mojo fork under
/// `./modular` (git-ignored, ~1.2 GB), or rebase our `kortex` overlay branch
/// onto upstream. See docs/mojo-fork.md. `MODULAR_FORK_URL` overrides the fork.
pub fn mojo_fork(args: &[String]) {
    const UPSTREAM: &str = "https://github.com/modular/modular.git";
    let dir = repo_root().join("modular");
    let fork = std::env::var("MODULAR_FORK_URL").unwrap_or_else(|_| "https://github.com/H4D3ZS/modular.git".into());
    let sync = args.iter().any(|a| a == "--sync");
    let r = (|| {
        if sync {
            if !dir.join(".git").exists() {
                return Err(format!("no checkout at {}; run without --sync first", dir.display()));
            }
            if git(&dir, &["remote", "get-url", "upstream"]).is_err() {
                git(&dir, &["remote", "add", "upstream", UPSTREAM])?;
            }
            git(&dir, &["fetch", "--depth=1", "upstream", "main"])?;
            if git(&dir, &["checkout", "kortex"]).is_err() {
                git(&dir, &["checkout", "-b", "kortex"])?;
            }
            git(&dir, &["rebase", "upstream/main"]).map_err(|e| format!("{e}\nresolve conflicts in {}, then `git rebase --continue`", dir.display()))?;
            println!("synced. Pixi/bazel lockfiles moved; you may need: cd modular && pixi install");
            return Ok(());
        }
        if dir.join(".git").exists() {
            println!("modular/ already checked out. Use --sync to update.");
            return Ok(());
        }
        let clone = |url: &str| run(Command::new("git").args(["clone", "--depth=1", "--filter=blob:none", url]).arg(&dir));
        if clone(&fork).is_err() {
            eprintln!("fork clone failed; falling back to upstream (create the fork with `gh repo fork modular/modular --clone=false`, then set MODULAR_FORK_URL)");
            clone(UPSTREAM)?;
        }
        let _ = git(&dir, &["checkout", "-b", "kortex"]);
        println!(
            "modular/ ready. Next: cd modular && pixi install{}, then\n  cd Mojo && pixi run mojo build ../../tools/mojo-knn/knn.mojo -o ../../tools/mojo-knn/knn\nKortex kernels live on the 'kortex' branch; `cargo xtask mojo-fork --sync` rebases them.",
            if on_path("pixi") { "" } else { " (install pixi first: https://pixi.sh)" }
        );
        Ok(())
    })();
    if let Err(e) = r {
        fail(&e);
    }
}
