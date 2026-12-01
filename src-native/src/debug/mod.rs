//! Native debugger: a `dap` session on a worker thread, its UI state, and the
//! Run & Debug panel pieces. Nothing here runs a program until the user clicks Run.

pub mod actions;
pub mod apply;
pub mod controller;
pub mod gutter;
pub mod input;
pub mod launch;
pub mod persist;
pub mod state;
pub mod ui_breakpoints;
pub mod ui_toolbar;
pub mod ui_views;
pub mod worker;

#[cfg(test)]
mod e2e_tests;
