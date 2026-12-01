//! OS sandbox for extension processes. One implementation per OS behind the
//! [`Sandbox`] trait.
//!
//! An extension process needs no ambient authority: it reaches the workspace,
//! settings and network only through the IPC API, which is capability-gated in
//! the IDE. So every extension gets the same process policy: no network, no
//! file writes, reads limited to its own binary and system libraries (home
//! directory denied). Declared capabilities widen what the *IDE* does on its
//! behalf, never what the process can do directly.

use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
mod windows;

#[cfg(target_os = "linux")]
pub use linux::LinuxSandbox as PlatformSandbox;
#[cfg(target_os = "macos")]
pub use macos::MacSandbox as PlatformSandbox;
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub use windows::NoSandbox as PlatformSandbox;
#[cfg(target_os = "macos")]
pub use macos::profile;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    /// Network, writes and home reads are blocked by the OS.
    Enforced,
    /// This platform cannot sandbox: the user must explicitly allow running unsandboxed.
    Unavailable,
}

#[derive(Clone, Debug)]
pub struct Policy {
    /// Directory holding the extension binary (readable and executable).
    pub exec_dir: PathBuf,
    /// Directories whose contents must stay unreadable (the user's home).
    pub deny_read: Vec<PathBuf>,
    /// Always false for extension processes; network goes through the IDE.
    pub network: bool,
}

impl Policy {
    pub fn for_extension(exec_dir: &Path) -> Self {
        Self { exec_dir: exec_dir.to_path_buf(), deny_read: dirs::home_dir().into_iter().collect(), network: false }
    }
}

pub trait Sandbox: Send + Sync {
    fn name(&self) -> &'static str;
    fn level(&self) -> Level;
    /// A command that runs `bin` under the sandbox.
    fn command(&self, bin: &Path, policy: &Policy) -> Result<Command, String>;
}

pub fn platform() -> Box<dyn Sandbox> {
    Box::new(PlatformSandbox)
}
