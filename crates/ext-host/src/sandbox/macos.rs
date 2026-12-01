//! macOS: a seatbelt profile applied with `sandbox-exec`.

use std::path::Path;
use std::process::Command;

use super::{Level, Policy, Sandbox};

pub struct MacSandbox;

fn quote(p: &Path) -> Result<String, String> {
    // Seatbelt matches resolved paths (/var -> /private/var), so canonicalize first.
    let resolved = p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    let s = resolved.to_str().ok_or("non-utf8 path in sandbox policy")?;
    if s.contains(['\n', '\r', '\0']) {
        return Err("control character in sandbox policy path".into());
    }
    Ok(format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"")))
}

/// SBPL profile text. Later rules win, so the exec dir allow follows the home deny.
pub fn profile(policy: &Policy) -> Result<String, String> {
    let mut p = String::from("(version 1)\n(allow default)\n");
    if !policy.network {
        p.push_str("(deny network*)\n");
    }
    p.push_str("(deny file-write*)\n");
    p.push_str("(allow file-write* (literal \"/dev/null\") (literal \"/dev/dtracehelper\"))\n");
    for d in &policy.deny_read {
        p.push_str(&format!("(deny file-read* (subpath {}))\n", quote(d)?));
    }
    p.push_str(&format!("(allow file-read* (subpath {}))\n", quote(&policy.exec_dir)?));
    Ok(p)
}

impl Sandbox for MacSandbox {
    fn name(&self) -> &'static str {
        "macOS seatbelt (sandbox-exec)"
    }

    fn level(&self) -> Level {
        if Path::new("/usr/bin/sandbox-exec").is_file() {
            Level::Enforced
        } else {
            Level::Unavailable
        }
    }

    fn command(&self, bin: &Path, policy: &Policy) -> Result<Command, String> {
        if self.level() != Level::Enforced {
            return Err("sandbox-exec not found".into());
        }
        let mut cmd = Command::new("/usr/bin/sandbox-exec");
        cmd.arg("-p").arg(profile(policy)?).arg("--").arg(bin);
        Ok(cmd)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn policy(home: &Path, exec: &Path) -> Policy {
        Policy { exec_dir: exec.to_path_buf(), deny_read: vec![home.to_path_buf()], network: false }
    }

    #[test]
    fn profile_denies_network_writes_and_home_then_allows_exec_dir() {
        let p = profile(&policy(Path::new("/Users/x"), Path::new("/Users/x/cache/ext"))).unwrap();
        let deny_home = p.find("(deny file-read* (subpath \"/Users/x\"))").unwrap();
        let allow_exec = p.find("(allow file-read* (subpath \"/Users/x/cache/ext\"))").unwrap();
        assert!(p.contains("(deny network*)") && p.contains("(deny file-write*)"));
        assert!(deny_home < allow_exec, "exec dir allow must come after the home deny");
    }

    #[test]
    fn quoting_blocks_profile_injection() {
        let evil = PathBuf::from("/tmp/a\") (allow network*) (\"");
        let p = profile(&policy(&evil, Path::new("/x"))).unwrap();
        assert!(p.contains("\\\") (allow network*)"));
        assert!(profile(&policy(Path::new("/a\nb"), Path::new("/x"))).is_err());
    }

    /// Real seatbelt: a sandboxed child cannot read a fake `~/.ssh`.
    #[test]
    fn sandboxed_child_cannot_read_fake_ssh_dir() {
        let home = tempfile::tempdir().unwrap();
        std::fs::create_dir(home.path().join(".ssh")).unwrap();
        let key = home.path().join(".ssh/id_test");
        std::fs::write(&key, "secret").unwrap();
        let exec = tempfile::tempdir().unwrap();
        let sb = MacSandbox;
        if sb.level() != Level::Enforced {
            return;
        }
        let pol = policy(home.path(), exec.path());
        let mut cmd = sb.command(Path::new("/bin/cat"), &pol).unwrap();
        let out = cmd.arg(&key).output().unwrap();
        assert!(!out.status.success(), "sandboxed cat read the key: {out:?}");
        assert!(!String::from_utf8_lossy(&out.stdout).contains("secret"));
        // Control: without the sandbox the same read works.
        let plain = Command::new("/bin/cat").arg(&key).output().unwrap();
        assert_eq!(plain.stdout, b"secret");
    }
}
