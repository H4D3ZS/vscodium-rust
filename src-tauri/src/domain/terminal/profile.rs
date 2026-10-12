//! One terminal that behaves the same on every platform.
//!
//! The problem this solves: a command that works in the IDE's terminal on macOS
//! should work on Windows. Today it does not, because the Windows fallback is
//! PowerShell — a different language, different quoting, different utilities.
//! Anything an agent or a project script writes (`ls | grep`, `rm -rf build`,
//! `export FOO=1`) silently means something else or nothing at all.
//!
//! So the terminal is POSIX everywhere, in this order:
//!
//! 1. **A bundled shell**, which needs no user setup. On Windows the portable
//!    Git for Windows tree the IDE already installs provides `bash` plus the
//!    coreutils in `usr/bin`.
//! 2. **A system POSIX shell** — the user's `$SHELL`, then zsh/bash/sh.
//! 3. **PowerShell, and then `cmd`**, as a last resort that is reported as a
//!    degraded mode rather than presented as equivalent.
//!
//! The POSIX utility directories go on the shell's `PATH` in all cases, so
//! `grep`, `sed` and `awk` exist even where the host has no `/usr/bin`.
//!
//! Selection is pure — facts in, choice out — so the precedence is covered by
//! tests on every platform rather than only on whichever one happens to run.

use std::path::PathBuf;

/// What kind of shell was found, and therefore how POSIX the terminal is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShellKind {
    /// `bash`, `zsh`, `sh`, `fish` — the portable case.
    Posix,
    /// PowerShell. Usable, but not the same language.
    PowerShell,
    /// `cmd.exe`. Last resort.
    Cmd,
}

impl ShellKind {
    /// Whether a POSIX command line can be expected to work.
    pub fn is_posix(self) -> bool {
        matches!(self, ShellKind::Posix)
    }
}

/// How the shell was found, which is what a diagnostic needs to say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShellSource {
    /// Shipped with or installed by the IDE — no user setup.
    Bundled,
    /// The user's `$SHELL`.
    UserDefault,
    /// Found on the resolved `PATH`.
    SystemPath,
    /// Nothing better existed.
    Fallback,
}

/// The chosen shell and everything needed to launch it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShellProfile {
    pub program: PathBuf,
    /// Arguments that make it an interactive login shell.
    pub args: Vec<String>,
    pub kind: ShellKind,
    pub source: ShellSource,
    /// Short label for the tab — `bash`, `zsh`, `pwsh`.
    pub label: String,
    /// Directories prepended to the shell's `PATH`, so POSIX utilities resolve.
    pub path_prepends: Vec<PathBuf>,
}

impl ShellProfile {
    /// Why this shell, in one line, for the terminal's status area.
    pub fn describe(&self) -> String {
        let how = match self.source {
            ShellSource::Bundled => "bundled",
            ShellSource::UserDefault => "your default shell",
            ShellSource::SystemPath => "found on PATH",
            ShellSource::Fallback => "fallback",
        };
        if self.kind.is_posix() {
            format!("{} ({how})", self.label)
        } else {
            // Said plainly: the difference will bite, and a user who knows why
            // can install the bundled shell.
            format!(
                "{} ({how}) — not a POSIX shell, so unix commands will not work",
                self.label
            )
        }
    }
}

/// Candidate shells, in preference order, as (path, source) pairs.
///
/// Taken as input so the ordering can be tested without a filesystem.
#[derive(Clone, Debug, Default)]
pub struct ShellCandidates {
    /// A shell the IDE ships or installed itself.
    pub bundled: Option<PathBuf>,
    /// `$SHELL`.
    pub user_default: Option<PathBuf>,
    /// POSIX shells found on the resolved `PATH`, in preference order.
    pub on_path: Vec<PathBuf>,
    /// PowerShell, if present.
    pub powershell: Option<PathBuf>,
    /// `cmd.exe`, if present.
    pub cmd: Option<PathBuf>,
    /// Directories holding POSIX utilities.
    pub posix_utils: Vec<PathBuf>,
}

/// Classify a shell by its filename.
pub fn classify(program: &std::path::Path) -> ShellKind {
    let name = program
        .file_stem()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match name.as_str() {
        "powershell" | "pwsh" => ShellKind::PowerShell,
        "cmd" => ShellKind::Cmd,
        // Everything else reaching here is a POSIX shell: bash, zsh, sh, fish,
        // dash, ash, busybox.
        _ => ShellKind::Posix,
    }
}

/// The label shown on the tab.
pub fn label_for(program: &std::path::Path) -> String {
    let stem = program
        .file_stem()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_else(|| "shell".into());
    match stem.as_str() {
        "powershell" => "pwsh".to_string(),
        other => other.to_string(),
    }
}

/// Arguments that make a shell interactive without running a user's full login
/// profile twice.
///
/// `fish` and `cmd` reject the POSIX flags, and passing them means a terminal
/// that fails to open at all.
pub fn interactive_args(program: &std::path::Path, kind: ShellKind) -> Vec<String> {
    let stem = program
        .file_stem()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match kind {
        ShellKind::PowerShell => vec!["-NoLogo".to_string()],
        ShellKind::Cmd => vec![],
        ShellKind::Posix => match stem.as_str() {
            // `--login` so the user's PATH and aliases are there, `-i` so it
            // behaves like a terminal.
            "bash" | "zsh" | "sh" | "dash" | "ash" => {
                vec!["--login".to_string(), "-i".to_string()]
            }
            // fish has no `--login -i` pair in that form.
            "fish" => vec!["--login".to_string()],
            // busybox needs the applet name.
            "busybox" => vec!["sh".to_string()],
            _ => vec!["-i".to_string()],
        },
    }
}

/// Pick the shell.
///
/// Bundled first on purpose: it is the only option that is the same on every
/// machine, which is the whole point of bundling one.
pub fn select(candidates: &ShellCandidates) -> Option<ShellProfile> {
    let build = |program: PathBuf, source: ShellSource| {
        let kind = classify(&program);
        ShellProfile {
            args: interactive_args(&program, kind),
            label: label_for(&program),
            kind,
            source,
            path_prepends: candidates.posix_utils.clone(),
            program,
        }
    };

    if let Some(p) = candidates.bundled.clone() {
        return Some(build(p, ShellSource::Bundled));
    }
    // The user's own shell beats a PATH scan: they chose it.
    if let Some(p) = candidates.user_default.clone() {
        if classify(&p).is_posix() {
            return Some(build(p, ShellSource::UserDefault));
        }
    }
    if let Some(p) = candidates.on_path.first().cloned() {
        return Some(build(p, ShellSource::SystemPath));
    }
    // Degraded, and `describe()` says so.
    if let Some(p) = candidates.powershell.clone() {
        return Some(build(p, ShellSource::Fallback));
    }
    if let Some(p) = candidates.cmd.clone() {
        return Some(build(p, ShellSource::Fallback));
    }
    None
}

/// Gather candidates from this machine.
///
/// The only part that touches the filesystem; [`select`] does the deciding.
pub fn discover() -> ShellCandidates {
    use crate::domain::services::runtime_env;
    use crate::domain::workspace::ide_shell;

    let mut c = ShellCandidates::default();

    // The portable Git tree the IDE installs provides bash plus coreutils on
    // Windows, and is the one shell guaranteed to be identical everywhere.
    c.bundled = ide_shell::resolve_git_bash_exe().filter(|p| p.is_file());
    c.posix_utils = ide_shell::git_bash_path_extensions();

    if let Some(sh) = std::env::var_os("SHELL").map(PathBuf::from) {
        if sh.is_file() {
            c.user_default = Some(sh);
        }
    }

    for name in ["zsh", "bash", "sh", "fish", "dash", "busybox"] {
        if let Some(p) = runtime_env::resolve_tool(&[name], None) {
            c.on_path.push(p);
        }
    }
    c.powershell = runtime_env::resolve_tool(&["pwsh", "powershell"], None);
    c.cmd = runtime_env::resolve_tool(&["cmd"], None);
    c
}

/// The profile for this machine.
pub fn current() -> Option<ShellProfile> {
    select(&discover())
}

/// `PATH` for the terminal: POSIX utilities first, then the resolved `PATH`.
pub fn terminal_path(profile: &ShellProfile) -> String {
    use crate::domain::services::runtime_env;
    let base = runtime_env::augmented_path();
    let prepends: Vec<&str> = profile
        .path_prepends
        .iter()
        .filter_map(|p| p.to_str())
        .collect();
    runtime_env::prepend_path(Some(&base), &prepends)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    #[test]
    fn a_bundled_shell_wins_because_it_is_the_same_everywhere() {
        let c = ShellCandidates {
            bundled: Some(p("/opt/ide/git/bin/bash")),
            user_default: Some(p("/bin/zsh")),
            on_path: vec![p("/bin/sh")],
            powershell: Some(p("C:/pwsh.exe")),
            ..Default::default()
        };
        let got = select(&c).unwrap();
        assert_eq!(got.source, ShellSource::Bundled);
        assert_eq!(got.kind, ShellKind::Posix);
        assert_eq!(got.label, "bash");
    }

    #[test]
    fn the_users_own_shell_beats_a_path_scan() {
        let c = ShellCandidates {
            user_default: Some(p("/bin/zsh")),
            on_path: vec![p("/bin/bash"), p("/bin/sh")],
            ..Default::default()
        };
        let got = select(&c).unwrap();
        assert_eq!(got.source, ShellSource::UserDefault);
        assert_eq!(got.label, "zsh");
    }

    #[test]
    fn a_non_posix_user_shell_does_not_win() {
        // `SHELL` set to cmd.exe should not make the terminal non-POSIX while a
        // real shell is available.
        let c = ShellCandidates {
            user_default: Some(p("C:/Windows/system32/cmd.exe")),
            on_path: vec![p("C:/git/bin/bash.exe")],
            ..Default::default()
        };
        let got = select(&c).unwrap();
        assert_eq!(got.kind, ShellKind::Posix);
        assert_eq!(got.source, ShellSource::SystemPath);
    }

    #[test]
    fn powershell_is_a_last_resort_and_says_so() {
        let c = ShellCandidates {
            powershell: Some(p("C:/Program Files/PowerShell/pwsh.exe")),
            cmd: Some(p("C:/Windows/system32/cmd.exe")),
            ..Default::default()
        };
        let got = select(&c).unwrap();
        assert_eq!(got.kind, ShellKind::PowerShell);
        assert_eq!(got.source, ShellSource::Fallback);
        assert!(!got.kind.is_posix());
        // The user is told, rather than left to discover it when `ls` fails.
        assert!(got.describe().contains("not a POSIX shell"), "{}", got.describe());
    }

    #[test]
    fn cmd_is_below_powershell() {
        let only_cmd = ShellCandidates {
            cmd: Some(p("C:/Windows/system32/cmd.exe")),
            ..Default::default()
        };
        assert_eq!(select(&only_cmd).unwrap().kind, ShellKind::Cmd);

        let both = ShellCandidates {
            powershell: Some(p("C:/pwsh.exe")),
            cmd: Some(p("C:/cmd.exe")),
            ..Default::default()
        };
        assert_eq!(select(&both).unwrap().kind, ShellKind::PowerShell);
    }

    #[test]
    fn nothing_found_is_none_rather_than_a_guess() {
        // Launching a shell that does not exist gives an empty terminal with no
        // explanation; `None` lets the caller say what is wrong.
        assert!(select(&ShellCandidates::default()).is_none());
    }

    #[test]
    fn shells_are_classified_by_name_on_every_platform() {
        for posix in ["/bin/bash", "/bin/zsh", "/bin/sh", "/usr/bin/fish", "C:/git/bin/bash.exe"] {
            assert!(classify(&p(posix)).is_posix(), "{posix}");
        }
        for ps in ["C:/pwsh.exe", "C:/Windows/System32/WindowsPowerShell/v1.0/powershell.exe"] {
            assert_eq!(classify(&p(ps)), ShellKind::PowerShell, "{ps}");
        }
        assert_eq!(classify(&p("C:/Windows/system32/cmd.exe")), ShellKind::Cmd);
        // Case does not matter: Windows paths are routinely capitalised.
        assert_eq!(classify(&p("C:/CMD.EXE")), ShellKind::Cmd);
        assert_eq!(classify(&p("C:/PowerShell.exe")), ShellKind::PowerShell);
    }

    #[test]
    fn interactive_args_match_what_each_shell_accepts() {
        // Passing POSIX flags to fish or cmd means a terminal that never opens.
        assert_eq!(
            interactive_args(&p("/bin/bash"), ShellKind::Posix),
            vec!["--login", "-i"]
        );
        assert_eq!(
            interactive_args(&p("/usr/bin/fish"), ShellKind::Posix),
            vec!["--login"]
        );
        assert_eq!(
            interactive_args(&p("/bin/busybox"), ShellKind::Posix),
            vec!["sh"]
        );
        assert_eq!(
            interactive_args(&p("C:/pwsh.exe"), ShellKind::PowerShell),
            vec!["-NoLogo"]
        );
        assert!(interactive_args(&p("C:/cmd.exe"), ShellKind::Cmd).is_empty());
    }

    #[test]
    fn posix_utility_directories_travel_with_the_profile() {
        // The point of bundling: `grep` and `sed` exist even where the host has
        // no /usr/bin.
        let c = ShellCandidates {
            bundled: Some(p("C:/ide/git/bin/bash.exe")),
            posix_utils: vec![p("C:/ide/git/usr/bin"), p("C:/ide/git/bin")],
            ..Default::default()
        };
        let got = select(&c).unwrap();
        assert_eq!(got.path_prepends.len(), 2);
        assert!(got.path_prepends[0].ends_with("usr/bin"));
    }

    #[test]
    fn labels_are_short_and_lowercase() {
        assert_eq!(label_for(&p("/bin/ZSH")), "zsh");
        assert_eq!(label_for(&p("C:/git/bin/bash.exe")), "bash");
        // PowerShell gets the short name people use.
        assert_eq!(label_for(&p("C:/powershell.exe")), "pwsh");
        assert_eq!(label_for(&p("C:/pwsh.exe")), "pwsh");
    }

    #[test]
    fn a_posix_profile_describes_itself_without_a_warning() {
        let c = ShellCandidates {
            bundled: Some(p("/opt/git/bin/bash")),
            ..Default::default()
        };
        let d = select(&c).unwrap().describe();
        assert_eq!(d, "bash (bundled)");
        assert!(!d.contains("not a POSIX"));
    }
}
