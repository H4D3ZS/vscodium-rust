//! Workspace domain: specs/work-items DB, background workers, IDE shell
//! detection, visual lab graphs, attachments, test running, stop hooks.

#[cfg(feature = "tauri")]
pub mod attachment_manager;
/// Non-text file preview (images, Office containers). No tauri.
pub mod doc_preview;
pub mod ide_shell;
pub mod kairos;
/// Remote SSH workspaces (local mirror + rsync + exec). No tauri.
pub mod remote_ssh;
/// Portable settings bundle (export/import, credentials excluded). No tauri.
pub mod settings_bundle;
pub mod specs_db;
#[cfg(feature = "tauri")]
pub mod stop_hooks;
pub mod test_runner_service;
/// Disk-usage treemap (scan + squarified layout). No tauri.
pub mod treemap;
pub mod visual_lab;
pub mod workers;
/// Freehand whiteboard model (strokes, undo, persistence). No tauri.
pub mod whiteboard;
