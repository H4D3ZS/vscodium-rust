// The editor engine itself lives in the engine crate so its tests can run;
// it is re-exported here so `crate::editor::engine::…` still resolves.
pub use vscode_rust_app::domain::shell::editor_engine as engine;

pub mod view;
pub mod vsx;

pub use engine::*;
pub use view::{render_editor_pane, render_native_editor};
pub use vsx::*;
