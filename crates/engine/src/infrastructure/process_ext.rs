//! Hidden child processes: the std half lives in `core_kit::process_ext`;
//! the tokio `Command` impl stays here (core-kit is dependency-free).

pub use core_kit::process_ext::*;

pub trait TokioCommandExtHidden {
    fn hidden(&mut self) -> &mut Self;
    fn hidden_sidecar(&mut self) -> &mut Self;
    fn detached_sidecar(&mut self) -> &mut Self;
}

impl TokioCommandExtHidden for tokio::process::Command {
    fn hidden(&mut self) -> &mut Self {
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            self.creation_flags(CREATE_NO_WINDOW);
        }
        self
    }

    fn hidden_sidecar(&mut self) -> &mut Self {
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            self.creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP);
        }
        self
    }

    fn detached_sidecar(&mut self) -> &mut Self {
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            self.creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP | DETACHED_PROCESS);
        }
        self
    }
}
