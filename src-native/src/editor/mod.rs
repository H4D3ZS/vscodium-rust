// Keep the native editor view and document engine under one import.
pub use ::engine::domain::shell::editor_engine as engine;

pub mod comment;
pub(crate) mod find_bar;
pub mod line_edit;
pub mod line_ops;
#[cfg(test)]
mod line_ops_tests;
pub mod nav_history;
#[cfg(test)]
mod nav_tests;
pub mod selection_expand;
pub mod view;
pub mod vsx;

pub use engine::*;
pub use view::{render_editor_pane, render_native_editor};
pub use vsx::*;
