//! `textDocument/selectionRange`: the nested ranges a server offers around a
//! position, used by expand/shrink selection.

use super::client::{path_to_uri, LspPosition, LspRange, NativeLspClient};
use serde_json::{json, Value};
use std::path::Path;
use std::time::Duration;

/// Flatten a `SelectionRange` (range + parent chain) into ranges, innermost first.
pub fn parse_selection_range(item: &Value) -> Vec<LspRange> {
    let mut out = Vec::new();
    let mut cur = Some(item);
    while let Some(node) = cur {
        if let Some(r) = node.get("range").and_then(parse_range) {
            out.push(r);
        }
        cur = node.get("parent").filter(|p| !p.is_null());
    }
    out
}

fn parse_range(v: &Value) -> Option<LspRange> {
    let pos = |p: &Value| -> Option<LspPosition> {
        Some(LspPosition {
            line: p.get("line")?.as_u64()? as usize,
            character: p.get("character")?.as_u64()? as usize,
        })
    };
    Some(LspRange {
        start: pos(v.get("start")?)?,
        end: pos(v.get("end")?)?,
    })
}

impl NativeLspClient {
    /// Ranges around (`row`, `utf16_col`), innermost first. Empty when the
    /// server lacks the feature or does not answer within `timeout`.
    pub fn request_selection_range(
        &self,
        path: &Path,
        row: usize,
        utf16_col: usize,
        timeout: Duration,
    ) -> Vec<LspRange> {
        let params = json!({
            "textDocument": { "uri": path_to_uri(path) },
            "positions": [{ "line": row, "character": utf16_col }]
        });
        let Ok(resp) = self.send_request_timeout("textDocument/selectionRange", params, timeout)
        else {
            return Vec::new();
        };
        resp.get("result")
            .and_then(|r| r.as_array())
            .and_then(|a| a.first())
            .map(parse_selection_range)
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parent_chain_flattens_innermost_first() {
        let v = json!({
            "range": {"start": {"line": 1, "character": 4}, "end": {"line": 1, "character": 7}},
            "parent": {
                "range": {"start": {"line": 0, "character": 0}, "end": {"line": 3, "character": 1}}
            }
        });
        let ranges = parse_selection_range(&v);
        assert_eq!(ranges.len(), 2);
        assert_eq!(ranges[0].start.character, 4);
        assert_eq!(ranges[1].end.line, 3);
    }

    #[test]
    fn malformed_node_yields_nothing() {
        assert!(parse_selection_range(&json!({"range": {"start": 1}})).is_empty());
    }
}
