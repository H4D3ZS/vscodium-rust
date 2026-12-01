//! One resolver for the external tools the IDE shells out to.
//!
//! Lookup order, per tool:
//!   1. the tool's env override (`GO_IOS_PATH`, `FRIDA_PATH`, ...),
//!   2. `tools/bin/` next to the executable, or in the repo checkout the
//!      executable was built from (`cargo xtask setup` puts builds there),
//!   3. `PATH` (augmented, so a Dock-launched app still sees Homebrew).
//!
//! Nothing here knows a user name or a drive letter. See `docs/third-party.md`.

use crate::domain::services::runtime_env::resolve_tool;
use std::path::{Path, PathBuf};

/// How far up from the exe / cwd to look for a `tools/bin` directory. Covers
/// `target/{debug,release}/deps/` inside a checkout and an installed layout.
const MAX_ANCESTORS: usize = 6;

/// An external tool: its env override and the file names it can have.
#[derive(Clone, Copy, Debug)]
pub struct Tool<'a> {
    pub env: &'a str,
    pub names: &'a [&'a str],
}

/// go-ios (`ios` binary), built by `cargo xtask setup --only go-ios`.
pub const GO_IOS: Tool = Tool {
    env: "GO_IOS_PATH",
    names: &["ios", "go-ios"],
};
pub const FRIDA: Tool = Tool {
    env: "FRIDA_PATH",
    names: &["frida"],
};
pub const ZSIGN: Tool = Tool {
    env: "ZSIGN_PATH",
    names: &["zsign"],
};
pub const LDID: Tool = Tool {
    env: "LDID_PATH",
    names: &["ldid"],
};

/// Directories that may hold `tools/bin`, nearest first, de-duplicated.
fn bin_dirs() -> Vec<PathBuf> {
    let mut starts: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            starts.push(dir.to_path_buf());
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        starts.push(cwd);
    }
    let mut out: Vec<PathBuf> = Vec::new();
    for start in starts {
        for dir in start.ancestors().take(MAX_ANCESTORS) {
            let bin = dir.join("tools").join("bin");
            if bin.is_dir() && !out.contains(&bin) {
                out.push(bin);
            }
        }
    }
    out
}

/// Executable file name candidates for `name` on this OS.
fn file_names(name: &str) -> Vec<String> {
    if cfg!(windows) {
        vec![format!("{name}.exe"), name.to_string()]
    } else {
        vec![name.to_string()]
    }
}

/// Resolve `tool` using the order in the module docs.
pub fn find(tool: Tool<'_>) -> Option<PathBuf> {
    let dirs = bin_dirs();
    let mut candidates: Vec<String> = Vec::new();
    for name in tool.names {
        for dir in &dirs {
            for file in file_names(name) {
                candidates.push(dir.join(file).to_string_lossy().into_owned());
            }
        }
    }
    // Bare names last: `resolve_tool` searches PATH for anything without a
    // directory component, and tries the env override before everything.
    candidates.extend(tool.names.iter().map(|n| n.to_string()));
    let refs: Vec<&str> = candidates.iter().map(String::as_str).collect();
    resolve_tool(&refs, Some(tool.env))
}

/// Resolve an ad-hoc tool by name (env override `<NAME>_PATH`, upper-cased).
pub fn find_named(name: &str) -> Option<PathBuf> {
    let env = format!("{}_PATH", name.to_ascii_uppercase().replace('-', "_"));
    find(Tool {
        env: &env,
        names: &[name],
    })
}

pub fn go_ios() -> Option<PathBuf> {
    find(GO_IOS)
}

pub fn frida() -> Option<PathBuf> {
    find(FRIDA)
}

/// A prebuilt, signed WebDriverAgent runner: `WDA_PATH` (an `.ipa` or `.app`),
/// else `tools/bin/WebDriverAgentRunner-Runner.{ipa,app}`. WDA is built and
/// signed on a Mac by `cargo xtask setup --only wda`; other hosts point at it.
pub fn wda_runner() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("WDA_PATH").map(PathBuf::from) {
        if p.exists() {
            return Some(p);
        }
    }
    bin_dirs().into_iter().find_map(|dir| {
        [
            "WebDriverAgentRunner-Runner.ipa",
            "WebDriverAgentRunner-Runner.app",
        ]
        .iter()
        .map(|f| dir.join(f))
        .find(|p| p.exists())
    })
}

/// Root of the vendored third-party sources (`<repo>/third_party`), if present.
pub fn third_party_dir() -> Option<PathBuf> {
    let mut starts: Vec<PathBuf> = Vec::new();
    if let Some(root) = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2) {
        starts.push(root.to_path_buf());
    }
    if let Ok(exe) = std::env::current_exe() {
        starts.push(exe);
    }
    if let Ok(cwd) = std::env::current_dir() {
        starts.push(cwd);
    }
    starts
        .iter()
        .flat_map(|s| s.ancestors().take(MAX_ANCESTORS + 2))
        .map(|d| d.join("third_party"))
        .find(|d| d.is_dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_override_wins_over_everything() {
        let exe = std::env::current_exe().unwrap();
        std::env::set_var("TOOL_PATHS_TEST_PATH", &exe);
        assert_eq!(find_named("tool-paths-test"), Some(exe));
        std::env::remove_var("TOOL_PATHS_TEST_PATH");
    }

    #[test]
    fn unknown_tool_is_none_not_a_panic() {
        assert_eq!(find_named("definitely-not-a-real-binary-xyzzy"), None);
        let _ = (go_ios(), frida(), wda_runner(), third_party_dir());
    }
}
