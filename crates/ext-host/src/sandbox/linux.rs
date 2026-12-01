//! Linux: Landlock (filesystem + TCP) applied in the child before `exec`.
//! seccomp is not applied yet (see docs/extensions.md).

use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use landlock::{
    Access, AccessFs, AccessNet, PathBeneath, PathFd, Ruleset, RulesetAttr, RulesetCreatedAttr, ABI,
};

use super::{Level, Policy, Sandbox};

pub struct LinuxSandbox;

const SYSTEM_READ: &[&str] = &["/usr", "/lib", "/lib64", "/lib32", "/bin", "/sbin", "/etc/ld.so.cache", "/proc"];

fn restrict(read: &[PathBuf]) -> Result<(), landlock::RulesetError> {
    let abi = ABI::V4;
    let mut rs = Ruleset::default()
        .handle_access(AccessFs::from_all(abi))?
        .handle_access(AccessNet::from_all(abi))?
        .create()?;
    for p in read {
        if let Ok(fd) = PathFd::new(p) {
            rs = rs.add_rule(PathBeneath::new(fd, AccessFs::from_read(abi)))?;
        }
    }
    rs.restrict_self()?;
    Ok(())
}

impl Sandbox for LinuxSandbox {
    fn name(&self) -> &'static str {
        "Linux Landlock"
    }

    fn level(&self) -> Level {
        let probe = Ruleset::default().handle_access(AccessFs::from_all(ABI::V1)).and_then(|r| r.create());
        if probe.is_ok() {
            Level::Enforced
        } else {
            Level::Unavailable
        }
    }

    fn command(&self, bin: &Path, policy: &Policy) -> Result<Command, String> {
        if self.level() != Level::Enforced {
            return Err("Landlock is not available on this kernel".into());
        }
        let mut read: Vec<PathBuf> = SYSTEM_READ.iter().map(PathBuf::from).collect();
        read.push(policy.exec_dir.clone());
        let mut cmd = Command::new(bin);
        // SAFETY: only Landlock syscalls run between fork and exec.
        unsafe {
            cmd.pre_exec(move || restrict(&read).map_err(|e| std::io::Error::other(e.to_string())));
        }
        Ok(cmd)
    }
}
