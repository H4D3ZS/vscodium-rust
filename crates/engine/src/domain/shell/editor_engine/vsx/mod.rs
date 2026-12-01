// VSX: language services and the hook through which WASM extensions
// (`crates/ext-host-wasm`) contribute completions, hover and diagnostics.
//
// `manifest` and `manager` stayed in the shell crate: manifest parsing applies
// VS Code theme JSON to a gpui `Theme`, and the manager is built on it. They
// handle theme/grammar data only; no VS Code extension code is ever run.

pub mod ext_lang;
pub mod languages;

pub use ext_lang::*;
pub use languages::*;
