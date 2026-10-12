//! The bundled terminal: one POSIX shell and one line discipline, on every
//! platform.
//!
//! Two halves, both here because both were previously inline in the shell's
//! reader thread where neither could be tested:
//!
//! - [`profile`] decides *which* shell to run, preferring a bundled one so the
//!   same commands work on Windows as on macOS.
//! - [`stream`] turns PTY bytes into scrollback, and is the path every byte of
//!   output takes — so it is where the per-character locking, the UTF-8
//!   corruption and the unbounded buffer lived.

pub mod profile;
pub mod vt;
pub mod session;
pub mod shell;
pub mod stream;
