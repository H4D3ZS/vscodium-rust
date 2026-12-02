// LSP Subsystem module exports and manager.

pub mod client;
pub mod detector;
pub mod ext_servers;
pub mod selection_range;
pub mod signature_help;
mod transport;

pub use client::{
    parse_document_symbols, parse_text_edits, parse_workspace_edit, path_to_uri, uri_to_path,
    DocumentSymbol, LspCodeAction, LspPosition, LspRange, LspTextEdit, NativeLspClient, SymbolKind,
    WorkspaceEdit,
};
pub use detector::{detect_language_servers, DetectedLsp};

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

pub struct LspManager {
    pub workspace_root: PathBuf,
    pub clients: HashMap<String, Arc<NativeLspClient>>,
    pub detected_servers: Vec<DetectedLsp>,
}

impl LspManager {
    pub fn new(workspace_root: PathBuf) -> Self {
        Self::with_extension_cache(workspace_root, &ext_servers::cache_dir())
    }

    /// Approved Open VSX extension servers go first: the user picked them explicitly.
    pub fn with_extension_cache(workspace_root: PathBuf, cache: &std::path::Path) -> Self {
        let mut detected = ext_servers::extension_servers(cache);
        detected.extend(detect_language_servers());
        Self {
            workspace_root,
            clients: HashMap::new(),
            detected_servers: detected,
        }
    }

    /// Start the first available exact or family server, sharing it across dialects.
    pub fn ensure_client(&mut self, language: &str) -> Option<Arc<NativeLspClient>> {
        let language = language.to_ascii_lowercase();
        let (servers, clients) = (&self.detected_servers, &mut self.clients);
        for server in server_candidates(servers, &language) {
            if let Some(existing) = clients.get(&server.language) {
                return Some(existing.clone());
            }
            match NativeLspClient::new(&server.command, &server.args, &self.workspace_root) {
                Ok(client) => {
                    let client = Arc::new(client);
                    clients.insert(server.language.clone(), client.clone());
                    return Some(client);
                }
                Err(err) => eprintln!("{language}: {err}"),
            }
        }
        None
    }

    pub fn client_for(&self, language: &str) -> Option<Arc<NativeLspClient>> {
        let language = language.to_ascii_lowercase();
        let mut candidates = server_candidates(&self.detected_servers, &language);
        candidates.find_map(|server| self.clients.get(&server.language).cloned())
    }
}

fn server_candidates<'a>(
    servers: &'a [DetectedLsp],
    language: &'a str,
) -> impl Iterator<Item = &'a DetectedLsp> {
    let family = crate::languages::server_family(language);
    servers
        .iter()
        .filter(move |s| s.language == language)
        .chain(
            servers
                .iter()
                .filter(move |s| family != language && s.language == family),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_extension_server_precedes_family_fallback() {
        let servers =
            ["typescript", "javascript", "css", "cpp", "json"].map(|language| DetectedLsp {
                language: language.into(),
                command: language.into(),
                args: Vec::new(),
            });
        let candidates = |language| {
            server_candidates(&servers, language)
                .map(|s| s.language.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(candidates("javascript"), ["javascript", "typescript"]);
        assert_eq!(candidates("javascriptreact"), ["typescript"]);
        assert_eq!(candidates("typescriptreact"), ["typescript"]);
        assert_eq!(candidates("objective-c"), ["cpp"]);
        assert_eq!(candidates("scss"), ["css"]);
        assert_eq!(candidates("jsonc"), ["json"]);
        assert!(candidates("plaintext").is_empty());
    }

    #[test]
    fn test_lsp_manager_init() {
        let root = PathBuf::from(r"C:\test\workspace");
        let mgr = LspManager::new(root);
        // Ensure detector runs without panic
        let _ = mgr.detected_servers.len();
    }
}
