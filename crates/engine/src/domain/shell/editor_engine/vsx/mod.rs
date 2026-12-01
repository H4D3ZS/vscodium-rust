// VSX extension system: language services and the ext-host bridge.
//
// `manifest` and `manager` stayed in the shell crate: manifest parsing applies
// VS Code theme JSON to a gpui `Theme`, and the manager is built on it. Neither
// has tests, so neither had a reason to move.

pub mod ext_host;
pub mod ext_host_script;
pub mod languages;

pub use ext_host::*;
pub use languages::*;
