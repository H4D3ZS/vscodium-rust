//! The bundled terminal: one POSIX shell and one line discipline, on every
//! platform.
//!
//! - [`shell`] is the bundled POSIX shell; [`vt`] the terminal emulator.
//! - [`stream`] turns PTY bytes into scrollback, and is the path every byte of
//!   output takes — so it is where the per-character locking, the UTF-8
//!   corruption and the unbounded buffer lived.
//!
//! Depends only on std and core-kit; re-exported by the engine as `engine::domain::terminal`.

pub mod vt;
pub mod session;
pub mod shell;
pub mod stream;
