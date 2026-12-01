//! Hook for native extension language features. The app implements it over
//! `ext-host`; the engine only sees this trait.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::languages::HoverInfo;
use crate::domain::shell::editor_engine::completion::CompletionItem;
use crate::domain::shell::editor_engine::decorations::DiagnosticMarker;

pub trait ExtLanguageHost: Send + Sync + std::fmt::Debug {
    fn completions(
        &self,
        path: &Path,
        language: &str,
        row: usize,
        col: usize,
    ) -> Vec<CompletionItem>;
    fn hover(
        &self,
        path: &Path,
        language: &str,
        text: &str,
        row: usize,
        col: usize,
    ) -> Option<HoverInfo>;
    fn diagnostics(&self, path: &Path) -> Vec<DiagnosticMarker>;
    fn all_diagnostics(&self) -> HashMap<PathBuf, Vec<DiagnosticMarker>>;
}
