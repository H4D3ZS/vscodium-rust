//! CSS/SCSS/Less language server state and dispatch.

use crate::api;
use crate::diag::diagnostics;
use crate::doc::Doc;
use crate::rpc::{notification, Handler, Reply};
use crate::scan::Lang;
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};

const MAX_DOCS: usize = 256;
const MAX_DOC_BYTES: usize = 16 * 1024 * 1024;

#[derive(Default)]
pub struct CssServer {
    docs: HashMap<String, Doc>,
    order: VecDeque<String>,
}

pub fn lang_for(language_id: &str, uri: &str) -> Lang {
    match language_id {
        "scss" | "sass" => Lang::Scss,
        "less" => Lang::Less,
        "css" => Lang::Css,
        _ => match uri.rsplit('.').next() {
            Some("scss") => Lang::Scss,
            Some("less") => Lang::Less,
            _ => Lang::Css,
        },
    }
}

impl CssServer {
    fn store(&mut self, uri: &str, text: String, lang: Lang) -> bool {
        if text.len() > MAX_DOC_BYTES {
            return false;
        }
        if self.docs.insert(uri.to_string(), Doc::new(text, lang)).is_none() {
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
        let diags = self.docs.get(uri).map(diagnostics).unwrap_or_default();
        out.push(notification("textDocument/publishDiagnostics", json!({"uri": uri, "diagnostics": diags})));
    }
}

impl Handler for CssServer {
    fn handle(&mut self, method: &str, p: &Value, out: &mut Vec<Value>) -> Reply {
        let uri = p["textDocument"]["uri"].as_str().unwrap_or("").to_string();
        match method {
            "initialize" => Reply::Ok(json!({
                "capabilities": api::capabilities(),
                "serverInfo": {"name": "vscodium-css-ls", "version": env!("CARGO_PKG_VERSION")},
            })),
            "textDocument/didOpen" => {
                let td = &p["textDocument"];
                let lang = lang_for(td["languageId"].as_str().unwrap_or(""), &uri);
                if self.store(&uri, td["text"].as_str().unwrap_or("").to_string(), lang) {
                    self.publish(&uri, out);
                }
                Reply::None
            }
            "textDocument/didChange" => {
                let text = p["contentChanges"].as_array().and_then(|a| a.last()).and_then(|c| c["text"].as_str());
                if let (Some(text), Some(old)) = (text, self.docs.get(&uri).map(|d| d.lang)) {
                    if self.store(&uri, text.to_string(), old) {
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

impl CssServer {
    fn request(&self, method: &str, p: &Value, uri: &str) -> Reply {
        let Some(doc) = self.docs.get(uri) else {
            return if method.starts_with("textDocument/") { Reply::Ok(Value::Null) } else { Reply::None };
        };
        match api::request(doc, uri, method, p) {
            Some(Ok(v)) => Reply::Ok(v),
            Some(Err((c, m))) => Reply::Err(c, m),
            None if method.starts_with('$') || method.ends_with("initialized") => Reply::None,
            None => Reply::Err(-32601, format!("method not found: {method}")),
        }
    }
}
