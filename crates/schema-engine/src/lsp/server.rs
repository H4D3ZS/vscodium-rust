//! Connection setup and the main message loop.

use super::config::Config;
use super::{Language, Parsed};
use crate::assoc::{Associations, Catalog};
use crate::engine::{default_loader, SchemaEngine};
use crate::line_index::LineIndex;
use crossbeam_channel::{unbounded, Receiver, Sender};
use lsp_server::{Connection, Message};
use lsp_types::{
    CompletionOptions, FoldingRangeProviderCapability, HoverProviderCapability, InitializeParams, OneOf, SelectionRangeProviderCapability,
    ServerCapabilities, TextDocumentSyncCapability, TextDocumentSyncKind,
};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

pub(super) struct Doc {
    pub text: String,
    pub path: String,
    pub parsed: Parsed,
    pub index: LineIndex,
    pub too_large: bool,
}

pub(super) enum Internal {
    Loaded(String),
}

pub(super) struct State {
    pub lang: Arc<dyn Language>,
    pub out: Sender<Message>,
    pub docs: HashMap<String, Doc>,
    pub cfg: Config,
    pub assoc: Associations,
    pub engine: Arc<SchemaEngine>,
    pub loading: HashSet<String>,
    pub internal: Sender<Internal>,
}

fn cache_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("VSCODIUM_LS_CACHE") {
        return Some(PathBuf::from(d));
    }
    std::env::var_os("HOME").or_else(|| std::env::var_os("LOCALAPPDATA")).map(|h| PathBuf::from(h).join(".cache").join("vscodium-ls"))
}

fn offline_env() -> bool {
    std::env::var_os("VSCODIUM_LS_OFFLINE").is_some()
}

impl State {
    fn new(lang: Arc<dyn Language>, out: Sender<Message>, internal: Sender<Internal>) -> Self {
        let cfg = Config::default();
        let engine = Arc::new(SchemaEngine::new(default_loader(cache_dir(), offline_env())));
        let mut s = Self { lang, out, docs: HashMap::new(), cfg, assoc: Associations::new(Catalog::bundled()), engine, loading: HashSet::new(), internal };
        s.sync_assoc();
        s
    }

    /// Push settings into the association table and rebuild the loader if downloads were toggled.
    pub(super) fn sync_assoc(&mut self) {
        self.assoc.user = self.cfg.schemas.clone();
        self.assoc.use_catalog = self.cfg.use_catalog;
        self.assoc.workspace_uri = self.cfg.workspace_uri.clone();
    }

    pub(super) fn apply_settings(&mut self, settings: &serde_json::Value) {
        self.lang.apply_settings(settings, &mut self.cfg);
        self.sync_assoc();
        // A fresh engine also drops every cached schema, which is what a settings change needs.
        let offline = offline_env() || !self.cfg.download;
        self.engine = Arc::new(SchemaEngine::new(default_loader(cache_dir(), offline)));
    }
}

fn capabilities(lang: &dyn Language) -> ServerCapabilities {
    ServerCapabilities {
        text_document_sync: Some(TextDocumentSyncCapability::Kind(TextDocumentSyncKind::FULL)),
        completion_provider: Some(CompletionOptions { trigger_characters: Some(lang.trigger_characters()), ..Default::default() }),
        hover_provider: Some(HoverProviderCapability::Simple(true)),
        document_symbol_provider: Some(OneOf::Left(true)),
        folding_range_provider: Some(FoldingRangeProviderCapability::Simple(true)),
        selection_range_provider: Some(SelectionRangeProviderCapability::Simple(true)),
        document_formatting_provider: Some(OneOf::Left(true)),
        ..Default::default()
    }
}

/// Serve over stdin/stdout until the client exits.
pub fn run_stdio(lang: Arc<dyn Language>) -> Result<(), Box<dyn std::error::Error + Sync + Send>> {
    let (conn, io) = Connection::stdio();
    run(conn, lang)?;
    io.join()?;
    Ok(())
}

/// Serve on an existing connection (in-memory in tests).
pub fn run(conn: Connection, lang: Arc<dyn Language>) -> Result<(), Box<dyn std::error::Error + Sync + Send>> {
    let (id, init) = conn.initialize_start()?;
    let params: InitializeParams = serde_json::from_value(init)?;
    let caps = serde_json::json!({
        "capabilities": capabilities(lang.as_ref()),
        "serverInfo": { "name": format!("vscodium-{}-ls", lang.name()), "version": env!("CARGO_PKG_VERSION") },
    });
    conn.initialize_finish(id, caps)?;
    let (itx, irx) = unbounded();
    let mut st = State::new(lang, conn.sender.clone(), itx);
    st.cfg.workspace_uri = workspace_uri(&params);
    if let Some(opts) = params.initialization_options {
        st.apply_settings(&opts);
    }
    st.sync_assoc();
    main_loop(&conn, &mut st, &irx)
}

#[allow(deprecated)]
fn workspace_uri(p: &InitializeParams) -> Option<String> {
    p.workspace_folders.as_ref().and_then(|f| f.first()).map(|f| f.uri.as_str().to_string()).or_else(|| p.root_uri.as_ref().map(|u| u.as_str().to_string()))
}

fn main_loop(conn: &Connection, st: &mut State, irx: &Receiver<Internal>) -> Result<(), Box<dyn std::error::Error + Sync + Send>> {
    loop {
        crossbeam_channel::select! {
            recv(conn.receiver) -> msg => match msg {
                Ok(Message::Request(req)) => {
                    if conn.handle_shutdown(&req)? {
                        return Ok(());
                    }
                    st.on_request(req);
                }
                Ok(Message::Notification(n)) => st.on_notification(n),
                Ok(Message::Response(_)) => {}
                Err(_) => return Ok(()),
            },
            recv(irx) -> ev => if let Ok(Internal::Loaded(uri)) = ev {
                st.loading.remove(&uri);
                st.republish_all();
            },
        }
    }
}
