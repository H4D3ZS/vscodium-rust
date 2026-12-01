//! Platforms without a sandbox implementation (Windows today: AppContainer /
//! low-integrity tokens are not implemented). The host refuses to start the
//! extension unless the user explicitly allowed running it unsandboxed.

use std::path::Path;
use std::process::Command;

use super::{Level, Policy, Sandbox};

pub struct NoSandbox;

impl Sandbox for NoSandbox {
    fn name(&self) -> &'static str {
        "none (unsandboxed)"
    }

    fn level(&self) -> Level {
        Level::Unavailable
    }

    fn command(&self, bin: &Path, _policy: &Policy) -> Result<Command, String> {
        Ok(Command::new(bin))
    }
}
