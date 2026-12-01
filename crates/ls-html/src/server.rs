//! HTML language server state and dispatch. `<style>` requests are
//! answered in-process by `ls-css`; `<script>` regions are only exposed.

use crate::doc::HtmlDoc;
use crate::{complete, diag, embedded, format, hover, linked, links, symbols};
use ls_css::rpc::{notification, Handler, Reply};
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};

const MAX_DOCS: usize = 128;
const MAX_DOC_BYTES: usize = 16 * 1024 * 1024;

#[derive(Default)]
pub struct HtmlServer {
    docs: HashMap<String, HtmlDoc>,
    order: VecDeque<String>,
}

pub fn capabilities() -> Value {
    json!({
        "textDocumentSync": {"openClose": true, "change": 1},
        "completionProvider": {"triggerCharacters": ["<", "/", " ", "=", "\"", "'", ":", "-", ".", "#", "!", ">"]},
        "hoverProvider": true,
        "documentSymbolProvider": true,
        "foldingRangeProvider": true,
        "linkedEditingRangeProvider": true,
        "documentLinkProvider": {"resolveProvider": false},
        "documentFormattingProvider": true,
        "colorProvider": true,
        "documentColorProvider": true,
        "experimental": {"embeddedRegions": "html/embeddedRegions", "autoInsert": "html/autoInsert"},
    })
}

impl HtmlServer {
    fn store(&mut self, uri: &str, text: String) -> bool {
        if text.len() > MAX_DOC_BYTES {
            return false;
        }
        if self.docs.insert(uri.to_string(), HtmlDoc::new(text)).is_none() {
            self.order.push_back(uri.to_string());
            while self.order.len() > MAX_DOCS {
                if let Some(old) = self.order.pop_front() {
                    self.docs.remove(&old);
                }
            }
        }
        true
    }

    fn publish(&self, uri: &str, out: &mut Vec<Value>) {
        let diags = self.docs.get(uri).map(diag::diagnostics).unwrap_or_default();
        out.push(notification("textDocument/publishDiagnostics", json!({"uri": uri, "diagnostics": diags})));
    }
}

impl Handler for HtmlServer {
    fn handle(&mut self, method: &str, p: &Value, out: &mut Vec<Value>) -> Reply {
        let uri = p["textDocument"]["uri"].as_str().unwrap_or("").to_string();
        match method {
            "initialize" => Reply::Ok(json!({
                "capabilities": capabilities(),
                "serverInfo": {"name": "vscodium-html-ls", "version": env!("CARGO_PKG_VERSION")},
            })),
            "textDocument/didOpen" => {
                if self.store(&uri, p["textDocument"]["text"].as_str().unwrap_or("").to_string()) {
                    self.publish(&uri, out);
                }
                Reply::None
            }
            "textDocument/didChange" => {
                let text = p["contentChanges"].as_array().and_then(|a| a.last()).and_then(|c| c["text"].as_str());
                if let Some(text) = text {
                    if self.store(&uri, text.to_string()) {
                        self.publish(&uri, out);
                    }
                }
                Reply::None
            }
            "textDocument/didClose" => {
                self.docs.remove(&uri);
                self.order.retain(|u| *u != uri);
                out.push(notification("textDocument/publishDiagnostics", json!({"uri": uri, "diagnostics": []})));
                Reply::None
            }
            _ => self.request(method, p, &uri),
        }
    }
}

impl HtmlServer {
    fn request(&self, method: &str, p: &Value, uri: &str) -> Reply {
        if method == "textDocument/colorPresentation" {
            let empty = ls_css::doc::Doc::new(String::new(), ls_css::scan::Lang::Css);
            return match ls_css::api::request(&empty, uri, method, p) {
                Some(Ok(v)) => Reply::Ok(v),
                _ => Reply::None,
            };
        }
        let Some(doc) = self.docs.get(uri) else {
            return if method.contains('/') { Reply::Ok(Value::Null) } else { Reply::None };
        };
        match dispatch(doc, uri, method, p) {
            Some(Ok(v)) => Reply::Ok(v),
            Some(Err(m)) => Reply::Err(-32602, m),
            None if method.starts_with('$') => Reply::None,
            None => Reply::Err(-32601, format!("method not found: {method}")),
        }
    }
}

fn dispatch(doc: &HtmlDoc, uri: &str, method: &str, p: &Value) -> Option<Result<Value, String>> {
    let off = || doc.offset(&p["position"]);
    let in_css = || doc.css.as_ref().filter(|_| doc.region_at(off(), "css").is_some());
    Some(Ok(match method {
        "textDocument/completion" | "textDocument/hover" => {
            if let Some(css) = in_css() {
                return ls_css::api::request(css, uri, method, p).map(|r| r.map_err(|e| e.1));
            }
            if method.ends_with("hover") { hover::hover(doc, off()) } else { complete::completion(doc, off()) }
        }
        "textDocument/documentColor" => match &doc.css {
            Some(css) => return ls_css::api::request(css, uri, method, p).map(|r| r.map_err(|e| e.1)),
            None => json!([]),
        },
        "textDocument/documentSymbol" => json!(symbols::document_symbols(doc)),
        "textDocument/foldingRange" => json!(symbols::folding_ranges(doc)),
        "textDocument/linkedEditingRange" => linked::linked_editing_ranges(doc, off()),
        "textDocument/documentLink" => json!(links::document_links(doc, uri)),
        "textDocument/formatting" => format::formatting(doc, &p["options"]),
        "html/embeddedRegions" => embedded::regions_json(doc),
        "html/autoInsert" => linked::auto_insert(doc, off(), p["kind"].as_str().unwrap_or("autoClose")),
        _ => return None,
    }))
}
