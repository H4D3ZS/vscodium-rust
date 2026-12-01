//! Request and notification handlers.

use super::convert::{completion_item, document_symbol, markdown, Text};
use super::server::{Doc, State};
use super::{Parsed, MAX_DOC_BYTES};
use crate::ast::Node;
use crate::complete::{complete, Request as CompleteReq};
use crate::hover::hover;
use crate::line_index::LineIndex;
use crate::outline::{folding, selection_chain, symbols, FoldKind};
use lsp_server::{Notification, Request, RequestId, Response};
use lsp_types::notification::{DidChangeConfiguration, DidChangeTextDocument, DidCloseTextDocument, DidOpenTextDocument, Notification as _};
use lsp_types::request::{Completion, DocumentSymbolRequest, FoldingRangeRequest, Formatting, HoverRequest, Request as _, SelectionRangeRequest};
use lsp_types::{
    CompletionParams, CompletionResponse, DidChangeConfigurationParams, DidChangeTextDocumentParams, DidCloseTextDocumentParams,
    DidOpenTextDocumentParams, DocumentFormattingParams, DocumentSymbolParams, DocumentSymbolResponse, FoldingRange, FoldingRangeKind,
    FoldingRangeParams, Hover, HoverContents, HoverParams, SelectionRange, SelectionRangeParams, TextEdit,
};
use serde::Serialize;

fn uri_path(uri: &str) -> String {
    url::Url::parse(uri).ok().and_then(|u| u.to_file_path().ok()).map_or_else(|| uri.to_string(), |p| p.to_string_lossy().into_owned())
}

/// Root containing `offset`, else the closest one before it, else the first.
fn pick_root(roots: &[Node], offset: usize) -> Option<&Node> {
    roots.iter().find(|r| r.contains(offset)).or_else(|| roots.iter().rev().find(|r| r.end <= offset)).or_else(|| roots.first())
}

impl State {
    fn reply<T: Serialize>(&self, id: RequestId, result: T) {
        let _ = self.out.send(lsp_server::Message::Response(Response::new_ok(id, result)));
    }

    fn open(&mut self, uri: &str, text: String) {
        let path = uri_path(uri);
        let too_large = text.len() > MAX_DOC_BYTES;
        let parsed = if too_large { Parsed::default() } else { self.lang.parse(&text, &path) };
        let index = LineIndex::new(if too_large { "" } else { &text });
        self.docs.insert(uri.to_string(), Doc { text: if too_large { String::new() } else { text }, path, parsed, index, too_large });
        self.publish(uri);
    }

    pub(super) fn on_notification(&mut self, n: Notification) {
        match n.method.as_str() {
            DidOpenTextDocument::METHOD => {
                if let Ok(p) = serde_json::from_value::<DidOpenTextDocumentParams>(n.params) {
                    self.open(p.text_document.uri.as_str(), p.text_document.text);
                }
            }
            DidChangeTextDocument::METHOD => {
                if let Ok(p) = serde_json::from_value::<DidChangeTextDocumentParams>(n.params) {
                    if let Some(c) = p.content_changes.into_iter().last() {
                        self.open(p.text_document.uri.as_str(), c.text);
                    }
                }
            }
            DidCloseTextDocument::METHOD => {
                if let Ok(p) = serde_json::from_value::<DidCloseTextDocumentParams>(n.params) {
                    let uri = p.text_document.uri.as_str().to_string();
                    self.docs.remove(&uri);
                    let clear = lsp_types::PublishDiagnosticsParams { uri: p.text_document.uri, diagnostics: Vec::new(), version: None };
                    let note = Notification::new("textDocument/publishDiagnostics".into(), clear);
                    let _ = self.out.send(lsp_server::Message::Notification(note));
                }
            }
            DidChangeConfiguration::METHOD => {
                if let Ok(p) = serde_json::from_value::<DidChangeConfigurationParams>(n.params) {
                    self.apply_settings(&p.settings);
                    self.republish_all();
                }
            }
            _ => {}
        }
    }

    pub(super) fn on_request(&mut self, req: Request) {
        let id = req.id.clone();
        match req.method.as_str() {
            Completion::METHOD => {
                let r = serde_json::from_value::<CompletionParams>(req.params).ok().and_then(|p| self.completion(p));
                self.reply(id, r);
            }
            HoverRequest::METHOD => {
                let r = serde_json::from_value::<HoverParams>(req.params).ok().and_then(|p| self.hover(p));
                self.reply(id, r);
            }
            DocumentSymbolRequest::METHOD => {
                let r = serde_json::from_value::<DocumentSymbolParams>(req.params).ok().and_then(|p| self.symbols(p));
                self.reply(id, r);
            }
            FoldingRangeRequest::METHOD => {
                let r = serde_json::from_value::<FoldingRangeParams>(req.params).ok().and_then(|p| self.folds(p));
                self.reply(id, r);
            }
            SelectionRangeRequest::METHOD => {
                let r = serde_json::from_value::<SelectionRangeParams>(req.params).ok().and_then(|p| self.selections(p));
                self.reply(id, r);
            }
            Formatting::METHOD => {
                let r = serde_json::from_value::<DocumentFormattingParams>(req.params).ok().and_then(|p| self.formatting(p));
                self.reply(id, r);
            }
            m => {
                let err = Response::new_err(id, lsp_server::ErrorCode::MethodNotFound as i32, format!("unsupported: {m}"));
                let _ = self.out.send(lsp_server::Message::Response(err));
            }
        }
    }

    fn doc(&self, uri: &lsp_types::Uri) -> Option<&Doc> {
        self.docs.get(uri.as_str()).filter(|d| !d.too_large)
    }

    fn completion(&mut self, p: CompletionParams) -> Option<CompletionResponse> {
        let pos = p.text_document_position;
        let doc = self.doc(&pos.text_document.uri)?;
        let t = Text { text: &doc.text, index: &doc.index };
        let offset = t.offset(pos.position);
        let view = self.lang.completion_view(&doc.text, offset, &doc.path);
        let sref = self.assoc.resolve(&doc.path, view.parsed.roots.first(), self.lang.declared_schema(&doc.text, &doc.path).as_deref())?;
        let loaded = self.engine.load(&sref).ok()?;
        let doc = self.doc(&pos.text_document.uri)?;
        let root = pick_root(&view.parsed.roots, offset)?;
        let req = CompleteReq { reg: &loaded.registry, schema_uri: &loaded.uri, root, text: &view.text, offset, syntax: self.lang.syntax(), key_colon: view.key_colon };
        let t = Text { text: &doc.text, index: &doc.index };
        let items = complete(&req).into_iter().take(500).map(|c| completion_item(c, &t)).collect();
        Some(CompletionResponse::Array(items))
    }

    fn hover(&mut self, p: HoverParams) -> Option<Hover> {
        let pos = p.text_document_position_params;
        let doc = self.doc(&pos.text_document.uri)?;
        let t = Text { text: &doc.text, index: &doc.index };
        let offset = t.offset(pos.position);
        let sref = self.schema_for(doc)?;
        let loaded = self.engine.load(&sref).ok()?;
        let doc = self.doc(&pos.text_document.uri)?;
        let root = pick_root(&doc.parsed.roots, offset).filter(|r| r.contains(offset))?;
        let req = CompleteReq { reg: &loaded.registry, schema_uri: &loaded.uri, root, text: &doc.text, offset, syntax: self.lang.syntax(), key_colon: None };
        let h = hover(&req)?;
        let t = Text { text: &doc.text, index: &doc.index };
        Some(Hover { contents: HoverContents::Markup(markdown(h.markdown)), range: Some(t.range(h.range)) })
    }

    fn symbols(&mut self, p: DocumentSymbolParams) -> Option<DocumentSymbolResponse> {
        let doc = self.doc(&p.text_document.uri)?;
        let t = Text { text: &doc.text, index: &doc.index };
        let roots = &doc.parsed.roots;
        let list = if roots.len() > 1 {
            roots
                .iter()
                .enumerate()
                .map(|(i, r)| {
                    let kids = symbols(r);
                    let sym = crate::outline::Symbol {
                        name: format!("Document {}", i + 1),
                        detail: None,
                        kind: crate::outline::SymKind::Object,
                        range: (r.start, r.end),
                        selection: (r.start, r.start),
                        children: kids,
                    };
                    document_symbol(sym, &t)
                })
                .collect()
        } else {
            roots.iter().flat_map(symbols).map(|s| document_symbol(s, &t)).collect()
        };
        Some(DocumentSymbolResponse::Nested(list))
    }

    fn folds(&mut self, p: FoldingRangeParams) -> Option<Vec<FoldingRange>> {
        let doc = self.doc(&p.text_document.uri)?;
        let list = folding(&doc.parsed.roots, &doc.parsed.comments, &doc.text, &doc.index);
        Some(
            list.into_iter()
                .map(|(a, b, k)| FoldingRange {
                    start_line: a,
                    end_line: b,
                    start_character: None,
                    end_character: None,
                    kind: Some(if k == FoldKind::Comment { FoldingRangeKind::Comment } else { FoldingRangeKind::Region }),
                    collapsed_text: None,
                })
                .collect(),
        )
    }

    fn selections(&mut self, p: SelectionRangeParams) -> Option<Vec<SelectionRange>> {
        let doc = self.doc(&p.text_document.uri)?;
        let t = Text { text: &doc.text, index: &doc.index };
        Some(
            p.positions
                .iter()
                .map(|pos| {
                    let off = t.offset(*pos);
                    let mut chain = selection_chain(&doc.parsed.roots, off);
                    if chain.is_empty() {
                        chain.push((off, off));
                    }
                    let mut parent = None;
                    for r in chain.iter().rev() {
                        parent = Some(Box::new(SelectionRange { range: t.range(*r), parent }));
                    }
                    *parent.expect("chain is never empty")
                })
                .collect(),
        )
    }

    fn formatting(&mut self, p: DocumentFormattingParams) -> Option<Vec<TextEdit>> {
        let doc = self.doc(&p.text_document.uri)?;
        if !self.cfg.format {
            return Some(Vec::new());
        }
        let tab = p.options.tab_size as usize;
        let new = self.lang.format(&doc.text, &doc.parsed, tab, p.options.insert_spaces);
        let t = Text { text: &doc.text, index: &doc.index };
        match new {
            Some(n) if n != doc.text => Some(vec![TextEdit { range: t.range((0, doc.text.len())), new_text: n }]),
            _ => Some(Vec::new()),
        }
    }
}
