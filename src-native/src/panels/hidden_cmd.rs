//! Child processes spawned from panels must not flash a console window on Windows.

use std::ffi::OsStr;
use std::process::Command;

/// `Command::new` with `CREATE_NO_WINDOW` on Windows; a plain command elsewhere.
pub fn hidden_cmd(program: impl AsRef<OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}
