//! Environment allowlist for processes the agent spawns.
//!
//! The parent holds API keys and tokens; a child started on the model's behalf
//! must not inherit them (`env | curl ...`). Only variables a toolchain needs
//! are passed, and anything that looks like a credential is dropped even if it
//! is on the list.

use std::process::Command;

const ALLOWED: &[&str] = &[
    "PATH",
    "HOME",
    "USER",
    "LOGNAME",
    "SHELL",
    "LANG",
    "TERM",
    "COLORTERM",
    "TMPDIR",
    "TZ",
    "PWD",
    "CARGO_HOME",
    "RUSTUP_HOME",
    "GOPATH",
    "GOROOT",
    "NVM_DIR",
    "VOLTA_HOME",
    "PYENV_ROOT",
    "JAVA_HOME",
    "ANDROID_HOME",
    "ANDROID_SDK_ROOT",
    "SDKROOT",
    "DEVELOPER_DIR",
    "NO_PROXY",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "ALL_PROXY",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_CACHE_HOME",
    "XDG_RUNTIME_DIR",
    "DISPLAY",
    "SYSTEMROOT",
    "PATHEXT",
    "COMSPEC",
    "USERPROFILE",
    "APPDATA",
    "LOCALAPPDATA",
    "TEMP",
    "TMP",
    "PROGRAMFILES",
    "WINDIR",
];

/// Names that are credentials no matter what else matches.
fn is_credential_name(name: &str) -> bool {
    let n = name.to_ascii_uppercase();
    [
        "KEY",
        "TOKEN",
        "SECRET",
        "PASSWORD",
        "PASSWD",
        "CREDENTIAL",
        "AUTH",
        "SESSION",
    ]
    .iter()
    .any(|p| n.contains(p))
}

fn is_allowed(name: &str, value: &str) -> bool {
    if is_credential_name(name) {
        return false;
    }
    // Proxy URLs may embed `user:pass@`.
    if name.to_ascii_uppercase().ends_with("_PROXY") && value.contains('@') {
        return false;
    }
    ALLOWED.iter().any(|a| a.eq_ignore_ascii_case(name)) || name.starts_with("LC_")
}

/// Filter `vars` down to the allowlist. `extra` are tool-specific variables the
/// caller sets on purpose; they still may not be credentials.
pub fn sanitize(
    vars: impl IntoIterator<Item = (String, String)>,
    extra: &[(&str, &str)],
) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> =
        vars.into_iter().filter(|(k, v)| is_allowed(k, v)).collect();
    for (k, v) in extra {
        if !is_credential_name(k) {
            out.retain(|(ok, _)| ok != k);
            out.push((k.to_string(), v.to_string()));
        }
    }
    out
}

/// Replace `cmd`'s environment with the allowlisted slice of ours.
pub fn apply(cmd: &mut Command) {
    cmd.env_clear();
    cmd.envs(sanitize(std::env::vars(), &[]));
}

/// `Command::new(program)` with the allowlisted environment already applied.
pub fn command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut cmd = Command::new(program);
    apply(&mut cmd);
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars() -> Vec<(String, String)> {
        [
            ("PATH", "/usr/bin"),
            ("HOME", "/h"),
            ("LANG", "en_US.UTF-8"),
            ("LC_ALL", "C"),
            ("OPENAI_API_KEY", "sk-live"),
            ("ANTHROPIC_API_KEY", "sk-ant"),
            ("GITHUB_TOKEN", "ghp_x"),
            ("AWS_SECRET_ACCESS_KEY", "s"),
            ("SSH_AUTH_SOCK", "/s"),
            ("RANDOM_VAR", "x"),
            ("HTTPS_PROXY", "http://u:p@proxy:8080"),
        ]
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
    }

    #[test]
    fn child_env_lacks_api_keys_and_unlisted_vars() {
        let out = sanitize(vars(), &[("GOFLAGS", "-mod=mod"), ("MY_TOKEN", "x")]);
        let names: Vec<&str> = out.iter().map(|(k, _)| k.as_str()).collect();
        assert!(names.contains(&"PATH") && names.contains(&"HOME") && names.contains(&"LC_ALL"));
        assert!(names.contains(&"GOFLAGS"));
        for gone in [
            "OPENAI_API_KEY",
            "ANTHROPIC_API_KEY",
            "GITHUB_TOKEN",
            "AWS_SECRET_ACCESS_KEY",
            "SSH_AUTH_SOCK",
            "RANDOM_VAR",
            "HTTPS_PROXY",
            "MY_TOKEN",
        ] {
            assert!(!names.contains(&gone), "{gone} leaked");
        }
    }

    #[test]
    fn spawned_child_does_not_see_parent_secret() {
        std::env::set_var("OPENAI_API_KEY", "sk-test-child-env-leak");
        let mut cmd = Command::new("/usr/bin/env");
        apply(&mut cmd);
        let out = cmd.output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(
            !text.contains("OPENAI_API_KEY") && !text.contains("sk-test-child-env-leak"),
            "{text}"
        );
        assert!(text.contains("PATH="));
    }
}
