//! The VSX pieces that need the shell: manifest parsing (it applies VS Code
//! theme JSON to a gpui `Theme`) and the extension manager built on it. The
//! rest of VSX lives in the editor crate.

pub mod manager;
pub mod manifest;

pub use manager::*;
pub use manifest::*;
