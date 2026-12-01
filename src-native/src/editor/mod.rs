// The editor engine itself lives in the engine crate so its tests can run;
// it is re-exported here so `crate::editor::engine::…` still resolves.
pub use ::engine::domain::shell::editor_engine as engine;

pub mod comment;
pub mod line_edit;
pub mod line_ops;
pub mod nav_history;
pub mod selection_expand;
#[cfg(test)]
mod line_ops_tests;
#[cfg(test)]
mod nav_tests;
pub mod view;
pub mod vsx;

pub use engine::*;
pub use view::{render_editor_pane, render_native_editor};
pub use vsx::*;
