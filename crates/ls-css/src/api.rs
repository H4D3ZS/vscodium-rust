//! Per-document LSP request dispatch, reusable by embedders (HTML `<style>`).

use crate::doc::Doc;
use crate::format::{format, Options};
use crate::{color, complete, fold, hover, links, refs, selrange, symbols};
use serde_json::{json, Value};

pub type ApiResult = Result<Value, (i64, String)>;

pub fn capabilities() -> Value {
    json!({
        "textDocumentSync": {"openClose": true, "change": 1},
        "completionProvider": {"triggerCharacters": [":", " ", "@", "-", "$", ".", "#", "(", "!", "/"]},
        "hoverProvider": true,
        "documentColorProvider": true,
        "colorProvider": true,
        "documentSymbolProvider": true,
        "foldingRangeProvider": true,
        "selectionRangeProvider": true,
        "renameProvider": {"prepareProvider": true},
        "definitionProvider": true,
        "referencesProvider": true,
        "documentLinkProvider": {"resolveProvider": false},
        "documentFormattingProvider": true,
    })
}

/// Handle a document-scoped request. `None` when the method is not ours.
pub fn request(doc: &Doc, uri: &str, method: &str, p: &Value) -> Option<ApiResult> {
    let off = || doc.offset(&p["position"]);
    Some(match method {
        "textDocument/completion" => Ok(complete::completion(doc, off())),
        "textDocument/hover" => Ok(hover::hover(doc, off())),
        "textDocument/documentColor" => Ok(json!(color::document_colors(doc))),
        "textDocument/colorPresentation" => Ok(json!(color::presentations(&p["color"], &p["range"]))),
        "textDocument/documentSymbol" => Ok(json!(symbols::document_symbols(doc))),
        "textDocument/foldingRange" => Ok(json!(fold::folding_ranges(doc))),
        "textDocument/selectionRange" => {
            let ps = p["positions"].as_array().cloned().unwrap_or_default();
            Ok(json!(selrange::selection_ranges(doc, &ps)))
        }
        "textDocument/prepareRename" => Ok(refs::prepare_rename(doc, off())),
        "textDocument/rename" => refs::rename(doc, uri, off(), p["newName"].as_str().unwrap_or(""))
            .map_err(|m| (-32602, m)),
        "textDocument/definition" => {
            let mut locs = links::import_definition(doc, uri, off());
            if locs.is_empty() {
                locs = refs::definition(doc, uri, off());
            }
            Ok(json!(locs))
        }
        "textDocument/references" => Ok(json!(refs::references(doc, uri, off()))),
        "textDocument/documentLink" => Ok(json!(links::document_links(doc, uri))),
        "textDocument/formatting" => Ok(formatting(doc, &p["options"])),
        _ => return None,
    })
}

fn formatting(doc: &Doc, opts: &Value) -> Value {
    let tab = opts["tabSize"].as_u64().unwrap_or(2) as usize;
    let spaces = opts["insertSpaces"].as_bool().unwrap_or(true);
    let out = format(&doc.text, doc.lang, &Options::new(tab, spaces));
    if out == doc.text {
        return json!([]);
    }
    json!([{"range": doc.range(0, doc.text.len()), "newText": out}])
}
