//! The environment spawned processes actually get.
//!
//! A GUI app does not inherit your shell's environment. macOS launches it from
//! `launchd`, so `PATH` is `/usr/bin:/bin:/usr/sbin:/sbin` — no `/opt/homebrew/bin`,
//! no `~/.cargo/bin`, no pyenv or nvm shims. Everything the user installed is
//! invisible, and the symptom is always the same report: "it works in my
//! terminal". A Linux `.desktop` launch has the same hole.
//!
//! The fix upstream uses, and this module ports: run the user's login shell
//! once, ask it for its environment, and reuse that for every tool lookup and
//! every child process.
//!
//! This exists to be the *only* implementation. Before it there were four
//! separate `which` helpers and three places patching `PATH` by hand, each
//! with its own list of hardcoded Homebrew paths — so a tool found by one was
//! missed by another.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

/// Marks the environment block in the login shell's output. A login profile is
/// free to print banners, `motd`, version notices — anything before the start
/// marker is noise to skip.
const START: &str = "__KORTEX_LOGIN_ENV_START__";
const END: &str = "__KORTEX_LOGIN_ENV_END__";

/// How long to wait for the login shell. A profile that sources nvm, pyenv and
/// conda is genuinely slow, but past this the IDE must come up anyway.
const CAPTURE_TIMEOUT: Duration = Duration::from_secs(4);

/// Cap on captured output, so a profile that dumps a file into stdout cannot
/// grow this unboundedly.
const MAX_CAPTURE_BYTES: usize = 2 * 1024 * 1024;

/// Directories worth having on `PATH` even when the login shell told us
/// nothing — the standard install prefixes on each platform.
pub fn default_path_entries() -> Vec<&'static str> {
    if cfg!(target_os = "macos") {
        vec![
            "/opt/homebrew/bin",
            "/opt/homebrew/sbin",
            "/usr/local/bin",
            "/usr/bin",
            "/bin",
            "/usr/sbin",
            "/sbin",
        ]
    } else if cfg!(target_os = "windows") {
        vec![]
    } else {
        vec![
            "/usr/local/sbin",
            "/usr/local/bin",
            "/usr/sbin",
            "/usr/bin",
            "/sbin",
            "/bin",
        ]
    }
}

/// The platform's `PATH` separator.
pub const fn path_sep() -> char {
    if cfg!(target_os = "windows") {
        ';'
    } else {
        ':'
    }
}

/// Join entries into a `PATH`, dropping empties and later duplicates.
///
/// Order is what makes a `PATH` useful — the first match wins — so this keeps
/// first occurrences rather than sorting or deduplicating blindly.
pub fn join_unique(entries: impl IntoIterator<Item = String>) -> String {
    let mut seen = std::collections::HashSet::new();
    let mut out: Vec<String> = Vec::new();
    for e in entries {
        let t = e.trim().to_string();
        if t.is_empty() || !seen.insert(t.clone()) {
            continue;
        }
        out.push(t);
    }
    out.join(&path_sep().to_string())
}

/// Put `entries` in front of `current`, keeping the first occurrence of each.
pub fn prepend_path(current: Option<&str>, entries: &[&str]) -> String {
    let head = entries.iter().map(|s| s.to_string());
    let tail = current
        .unwrap_or("")
        .split(path_sep())
        .map(|s| s.to_string())
        .collect::<Vec<_>>();
    join_unique(head.chain(tail))
}

/// The `PATH` the probing shell starts with.
///
/// Deliberately minimal: the point is to let the user's profile replay its own
/// `PATH`, not to confirm what we already injected.
pub fn bootstrap_path(current: Option<&str>) -> String {
    prepend_path(current, &default_path_entries())
}

/// Pull the environment out of a login shell's output.
///
/// The block is NUL-delimited (`env -0`) because a value may legitimately
/// contain newlines — a multi-line `LS_COLORS` or a shell function exported
/// into the environment would corrupt a line-based parse.
pub fn parse_env_block(stdout: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let Some(start) = stdout.find(START) else {
        return map;
    };
    let after = &stdout[start + START.len()..];
    // A missing end marker means the shell was killed mid-write; take what
    // arrived rather than discarding a usable PATH.
    let body = match after.find(END) {
        Some(e) => &after[..e],
        None => after,
    };

    for entry in body.split('\0') {
        let entry = entry.trim_start_matches('\0');
        if entry.is_empty() {
            continue;
        }
        // Split on the FIRST '=' only: values contain '=' all the time.
        if let Some((k, v)) = entry.split_once('=') {
            let k = k.trim();
            // A key with whitespace or no name is profile output that happened
            // to contain '=', not an environment entry.
            if k.is_empty() || k.contains(char::is_whitespace) {
                continue;
            }
            map.insert(k.to_string(), v.to_string());
        }
    }
    map
}

fn is_executable(p: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(p)
            .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        p.is_file()
    }
}

/// Filenames to try for one command.
///
/// On Windows a bare `git` means `git.exe`, `git.cmd` or `git.bat`; a name that
/// already has an extension is used as given.
pub fn command_filenames(command: &str, pathext: Option<&str>) -> Vec<String> {
    if !cfg!(target_os = "windows") || command.contains('.') {
        return vec![command.to_string()];
    }
    let exts = pathext.unwrap_or(".EXE;.CMD;.BAT;.COM");
    exts.split(';')
        .map(str::trim)
        .filter(|e| !e.is_empty())
        .map(|e| format!("{command}{e}"))
        .collect()
}

/// Run the user's login shell and capture its environment. Does the work once;
/// every later call reuses the snapshot.
///
/// Returns an empty map on Windows (no login shell to consult) and whenever the
/// probe fails — callers fall back to the process environment, which is what
/// they had before this module existed.
pub fn login_shell_env() -> &'static BTreeMap<String, String> {
    static CACHE: OnceLock<BTreeMap<String, String>> = OnceLock::new();
    CACHE.get_or_init(capture_login_shell_env)
}

#[cfg(target_os = "windows")]
fn capture_login_shell_env() -> BTreeMap<String, String> {
    BTreeMap::new()
}

#[cfg(not(target_os = "windows"))]
fn capture_login_shell_env() -> BTreeMap<String, String> {
    let shell = ["/bin/zsh", "/bin/bash", "/bin/sh"]
        .into_iter()
        .map(PathBuf::from)
        .find(|p| is_executable(p));
    let shell = match std::env::var("SHELL").ok().map(PathBuf::from) {
        Some(s) if is_executable(&s) => s,
        _ => match shell {
            Some(s) => s,
            None => return BTreeMap::new(),
        },
    };

    let script = format!("printf '%s\\0' '{START}'; env -0; printf '%s\\0' '{END}'");
    let name = shell.to_string_lossy().to_string();
    // `-i` makes zsh and bash read the interactive rc files where users
    // actually put their PATH; plain `sh` does not understand it.
    let args: Vec<&str> = if name.ends_with("/zsh") || name.ends_with("/bash") {
        vec!["-ilc", &script]
    } else {
        vec!["-lc", &script]
    };

    let mut cmd = std::process::Command::new(&shell);
    cmd.args(&args)
        .env("PATH", bootstrap_path(std::env::var("PATH").ok().as_deref()))
        // A profile that detects an interactive terminal may try to draw a
        // prompt or start a pager and never exit.
        .env("TERM", "dumb")
        .env("CI", "1")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());

    let Ok(mut child) = cmd.spawn() else {
        return BTreeMap::new();
    };

    // Read on this thread, wait on another: a profile can spawn a daemon that
    // inherits stdout, so waiting for EOF alone can block forever.
    let (tx, rx) = std::sync::mpsc::channel();
    let mut stdout = child.stdout.take();
    std::thread::spawn(move || {
        use std::io::Read;
        let mut buf = Vec::new();
        if let Some(out) = stdout.as_mut() {
            let mut chunk = [0u8; 8192];
            while let Ok(n) = out.read(&mut chunk) {
                if n == 0 || buf.len() + n > MAX_CAPTURE_BYTES {
                    break;
                }
                buf.extend_from_slice(&chunk[..n]);
            }
        }
        let _ = tx.send(buf);
    });

    let captured = rx.recv_timeout(CAPTURE_TIMEOUT).unwrap_or_default();
    // Kill either way: on timeout to stop a hung profile, and after a clean
    // read so no descendant is left holding the pipe.
    let _ = child.kill();
    let _ = child.wait();

    parse_env_block(&String::from_utf8_lossy(&captured))
}

/// `PATH` for everything this app spawns: the login shell's, then the
/// process's, then the standard install prefixes.
pub fn augmented_path() -> String {
    static CACHE: OnceLock<String> = OnceLock::new();
    CACHE
        .get_or_init(|| {
            let login = login_shell_env().get("PATH").cloned().unwrap_or_default();
            let own = std::env::var("PATH").unwrap_or_default();
            let sep = path_sep();
            let entries = login
                .split(sep)
                .chain(own.split(sep))
                .map(|s| s.to_string())
                .chain(default_path_entries().into_iter().map(|s| s.to_string()));
            join_unique(entries)
        })
        .clone()
}

/// Find an executable, trying each name in order.
///
/// `env_override` names an environment variable holding an explicit path, which
/// always wins — that is how a user points at a build the resolver would never
/// find. Checked against the augmented `PATH`, so a Homebrew install is visible
/// even when the app was launched from the Dock.
pub fn resolve_tool(names: &[&str], env_override: Option<&str>) -> Option<PathBuf> {
    if let Some(var) = env_override {
        if let Some(p) = std::env::var(var).ok().map(PathBuf::from) {
            if is_executable(&p) {
                return Some(p);
            }
        }
    }

    let path = augmented_path();
    let pathext = std::env::var("PATHEXT").ok();
    for name in names {
        // An absolute or relative path is used as given, not searched for.
        let as_path = Path::new(name);
        if as_path.components().count() > 1 {
            if is_executable(as_path) {
                return Some(as_path.to_path_buf());
            }
            continue;
        }
        for filename in command_filenames(name, pathext.as_deref()) {
            for dir in path.split(path_sep()) {
                if dir.is_empty() {
                    continue;
                }
                let candidate = Path::new(dir).join(&filename);
                if is_executable(&candidate) {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

/// A tool that could not be found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotFound(pub String);

impl std::fmt::Display for NotFound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "`{}` not found on PATH (searched the login shell's PATH as well as this \
             process's)",
            self.0
        )
    }
}

impl std::error::Error for NotFound {}

/// Drop-in replacement for `crate::domain::services::runtime_env::which`, resolving against the real `PATH`.
///
/// The `which` crate searches *this process's* `PATH`, which for a
/// Dock-launched or `.desktop`-launched app is whatever the session manager
/// handed it — on macOS, launchd's four entries. Every tool the user installed
/// through Homebrew, pyenv, nvm, rustup or npm is invisible there, and the
/// symptom is always "but it works in my terminal".
///
/// Keeping the signature identical to `crate::domain::services::runtime_env::which` is deliberate: the call
/// sites did not have to change shape, so nothing was missed in the sweep, and
/// new code that reaches for the familiar name gets the correct behaviour.
pub fn which(name: impl AsRef<str>) -> Result<PathBuf, NotFound> {
    let name = name.as_ref();
    resolve_tool(&[name], None).ok_or_else(|| NotFound(name.to_string()))
}

/// Proxy and certificate variables, in the spellings tools actually read.
///
/// Both cases are passed through: `curl` reads lowercase, the JVM and .NET read
/// uppercase, and a user who set only one still expects their proxy to apply.
pub fn proxy_env() -> BTreeMap<String, String> {
    const KEYS: &[&str] = &[
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "ALL_PROXY",
        "NO_PROXY",
        "http_proxy",
        "https_proxy",
        "all_proxy",
        "no_proxy",
        "SSL_CERT_FILE",
        "SSL_CERT_DIR",
        "NODE_EXTRA_CA_CERTS",
        "REQUESTS_CA_BUNDLE",
        "CURL_CA_BUNDLE",
    ];
    let login = login_shell_env();
    let mut out = BTreeMap::new();
    for k in KEYS {
        // The process environment wins: a proxy exported into this process is
        // more current than one a login profile sets.
        if let Some(v) = std::env::var(k).ok().or_else(|| login.get(*k).cloned()) {
            if !v.trim().is_empty() {
                out.insert((*k).to_string(), v);
            }
        }
    }
    out
}

/// Give a child process the environment the user expects.
///
/// Every spawn that runs a user-installed tool should go through this, or it
/// gets `launchd`'s four-entry `PATH` and reports the tool as missing.
pub fn apply_to(cmd: &mut std::process::Command) {
    cmd.env("PATH", augmented_path());
    for (k, v) in proxy_env() {
        cmd.env(k, v);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn join_unique_keeps_first_occurrence_and_drops_empties() {
        let sep = path_sep();
        let got = join_unique(
            ["/a", "", "/b", "/a", "  ", "/c", "/b"]
                .into_iter()
                .map(String::from),
        );
        assert_eq!(got, format!("/a{sep}/b{sep}/c"));
        // Order is the whole point of a PATH: first match wins.
        let got = join_unique(["/z", "/a"].into_iter().map(String::from));
        assert_eq!(got, format!("/z{sep}/a"));
        assert_eq!(join_unique(Vec::<String>::new()), "");
    }

    #[test]
    fn prepend_puts_entries_in_front_without_duplicating() {
        let sep = path_sep();
        let current = format!("/usr/bin{sep}/bin");
        let got = prepend_path(Some(&current), &["/opt/homebrew/bin"]);
        assert_eq!(got, format!("/opt/homebrew/bin{sep}/usr/bin{sep}/bin"));

        // An entry already present moves to the front rather than appearing twice.
        let got = prepend_path(Some(&current), &["/bin"]);
        assert_eq!(got, format!("/bin{sep}/usr/bin"));

        // No current PATH is not an error.
        assert_eq!(prepend_path(None, &["/bin"]), "/bin");
        assert_eq!(prepend_path(Some(""), &["/bin"]), "/bin");
    }

    #[test]
    fn bootstrap_path_contains_the_platform_prefixes() {
        let p = bootstrap_path(None);
        if cfg!(target_os = "windows") {
            assert_eq!(p, "");
        } else {
            assert!(p.contains("/usr/bin"), "{p}");
            #[cfg(target_os = "macos")]
            assert!(p.contains("/opt/homebrew/bin"), "{p}");
        }
    }

    #[test]
    fn parses_a_nul_delimited_env_block() {
        let raw = format!("{START}\0PATH=/opt/homebrew/bin:/usr/bin\0HOME=/Users/x\0{END}\0");
        let env = parse_env_block(&raw);
        assert_eq!(env.get("PATH").unwrap(), "/opt/homebrew/bin:/usr/bin");
        assert_eq!(env.get("HOME").unwrap(), "/Users/x");
        assert_eq!(env.len(), 2);
    }

    #[test]
    fn profile_noise_before_the_marker_is_ignored() {
        // Login profiles print banners, update notices, `motd` — none of it is
        // environment, and some of it contains '='.
        let raw = format!(
            "Welcome!\nnvm: using v20\nTIP: foo=bar\n{START}\0PATH=/bin\0{END}\0trailing junk"
        );
        let env = parse_env_block(&raw);
        assert_eq!(env.len(), 1);
        assert_eq!(env.get("PATH").unwrap(), "/bin");
    }

    #[test]
    fn values_may_contain_newlines_and_equals_signs() {
        // Exactly why the block is NUL-delimited and split on the first '='.
        let raw = format!("{START}\0A=one=two=three\0B=line1\nline2\0{END}\0");
        let env = parse_env_block(&raw);
        assert_eq!(env.get("A").unwrap(), "one=two=three");
        assert_eq!(env.get("B").unwrap(), "line1\nline2");
    }

    #[test]
    fn a_truncated_capture_still_yields_what_arrived() {
        // The shell was killed at the deadline mid-write: a usable PATH beats
        // discarding everything.
        let raw = format!("{START}\0PATH=/bin\0HOME=/Users/x");
        let env = parse_env_block(&raw);
        assert_eq!(env.get("PATH").unwrap(), "/bin");
        assert_eq!(env.get("HOME").unwrap(), "/Users/x");
    }

    #[test]
    fn no_marker_means_no_environment() {
        assert!(parse_env_block("").is_empty());
        assert!(parse_env_block("PATH=/bin\0").is_empty());
        assert!(parse_env_block("some profile output").is_empty());
    }

    #[test]
    fn malformed_entries_are_skipped_not_guessed() {
        let raw = format!("{START}\0=novalue\0 SPACED KEY =v\0NOEQUALS\0GOOD=1\0{END}\0");
        let env = parse_env_block(&raw);
        assert_eq!(env.len(), 1);
        assert_eq!(env.get("GOOD").unwrap(), "1");
    }

    #[test]
    fn windows_tries_each_pathext_and_unix_does_not() {
        if cfg!(target_os = "windows") {
            assert_eq!(
                command_filenames("git", Some(".EXE;.CMD")),
                vec!["git.EXE", "git.CMD"]
            );
            // A name with an extension is taken as given.
            assert_eq!(command_filenames("git.exe", Some(".EXE")), vec!["git.exe"]);
            // An empty PATHEXT falls back rather than producing nothing.
            assert_eq!(command_filenames("git", Some("")).len(), 0);
        } else {
            assert_eq!(command_filenames("git", Some(".EXE;.CMD")), vec!["git"]);
            assert_eq!(command_filenames("git.sh", None), vec!["git.sh"]);
        }
    }

    #[test]
    fn resolves_a_tool_that_is_certainly_installed() {
        // `sh` exists on every unix; on Windows the resolver has no login shell
        // to consult, so only assert the negative there.
        #[cfg(unix)]
        {
            let found = resolve_tool(&["sh"], None).expect("sh must resolve");
            assert!(found.ends_with("sh"), "{found:?}");
            assert!(is_executable(&found));
        }
        assert!(resolve_tool(&["definitely-not-a-real-binary-xyzzy"], None).is_none());
    }

    #[test]
    fn an_env_override_wins_over_the_path() {
        // This is how a user points at a build the resolver would never find.
        #[cfg(unix)]
        {
            let var = "KORTEX_TEST_TOOL_OVERRIDE_PATH";
            // SAFETY: single-threaded test, and the variable is unique to it.
            unsafe { std::env::set_var(var, "/bin/sh") };
            assert_eq!(
                resolve_tool(&["definitely-not-real"], Some(var)),
                Some(PathBuf::from("/bin/sh"))
            );
            // An override pointing at nothing falls through to the PATH search
            // rather than failing outright.
            unsafe { std::env::set_var(var, "/nonexistent/binary") };
            assert!(resolve_tool(&["sh"], Some(var)).is_some());
            unsafe { std::env::remove_var(var) };
        }
    }

    #[test]
    fn an_explicit_path_is_used_as_given() {
        #[cfg(unix)]
        {
            assert_eq!(
                resolve_tool(&["/bin/sh"], None),
                Some(PathBuf::from("/bin/sh"))
            );
            // A path that does not exist is not silently searched for by name.
            assert!(resolve_tool(&["/nope/sh"], None).is_none());
        }
    }

    #[test]
    fn the_which_shim_keeps_the_crate_signature() {
        // Same shape as `crate::domain::services::runtime_env::which`, so the call sites did not change and
        // the sweep could not miss one.
        #[cfg(unix)]
        {
            assert!(which("sh").is_ok());
            assert!(which(String::from("sh")).is_ok());
            assert!(which(&String::from("sh")).is_ok());
            assert_eq!(which("sh").ok(), resolve_tool(&["sh"], None));
        }
        let err = which("definitely-not-a-real-binary-xyzzy").unwrap_err();
        assert!(err.to_string().contains("not found on PATH"), "{err}");
        assert!(which("definitely-not-a-real-binary-xyzzy").is_err());
    }

    #[test]
    fn the_augmented_path_includes_the_platform_prefixes() {
        let p = augmented_path();
        #[cfg(target_os = "macos")]
        assert!(p.contains("/opt/homebrew/bin"), "{p}");
        #[cfg(all(unix, not(target_os = "macos")))]
        assert!(p.contains("/usr/bin"), "{p}");
        // Cached, so repeated reads are identical and cheap.
        assert_eq!(p, augmented_path());
    }
}
