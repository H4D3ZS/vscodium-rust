// Keep the native editor view and the headless document engine under one import.
pub use ::editor as engine;

pub mod comment;
mod file_commands;
pub(crate) mod find_bar;
pub mod line_edit;
pub mod line_ops;
#[cfg(test)]
mod line_ops_tests;
pub mod nav_history;
#[cfg(test)]
mod nav_tests;
pub mod selection_expand;
pub mod sort_lines;
pub mod view;
pub mod vsx;

pub use engine::*;
pub use view::{render_editor_pane, render_native_editor};
pub use vsx::*;
mod close_tabs;
