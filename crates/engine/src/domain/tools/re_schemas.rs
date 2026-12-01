//! Schemas for the static reverse-engineering tools. Deliberately few and terse:
//! every definition is paid for in tokens on every model call.

use super::registry::ToolDefinition;
use serde_json::{json, Value};

/// Names of every RE tool, for dispatch and permission classification.
pub const RE_TOOLS: &[&str] = &[
    "re_inspect",
    "re_strings",
    "re_imports",
    "re_findings",
    "re_list",
    "re_decompile",
    "re_xrefs",
    "re_annotate",
];

fn def(name: &str, desc: &str, required: &[&str], props: Value) -> ToolDefinition {
    ToolDefinition {
        name: name.into(),
        description: desc.into(),
        input_schema: json!({ "type": "object", "properties": props, "required": required }),
    }
}

pub fn defs() -> Vec<ToolDefinition> {
    let path = json!({ "type": "string" });
    let filter = json!({ "type": "string", "description": "substring" });
    let addr = json!({ "type": "string", "description": "0x..." });
    vec![
        def("re_inspect", "Overview of a binary/APK/asar/firmware file. Never executes it. Target must be user-approved.", &["path"], json!({ "path": path })),
        def("re_strings", "Strings found in the file.", &["path"], json!({ "path": path, "filter": filter, "limit": { "type": "integer" } })),
        def("re_imports", "Imports and exports.", &["path"], json!({ "path": path, "filter": filter })),
        def("re_findings", "Suspicious indicators with evidence offsets and limitations.", &["path"], json!({ "path": path, "filter": filter })),
        def("re_list", "List functions, entries (classes/files/signatures) or sections.", &["path", "what"], json!({
            "path": path, "what": { "type": "string", "enum": ["functions", "entries", "sections"] }, "filter": filter })),
        def("re_decompile", "Pseudocode (or asm) of one function via IDA or Ghidra if installed.", &["path", "function"], json!({
            "path": path, "function": { "type": "string", "description": "name or 0x..." }, "asm": { "type": "boolean" } })),
        def("re_xrefs", "Cross-references to an address (needs IDA or Ghidra).", &["path", "address"], json!({ "path": path, "address": addr })),
        def("re_annotate", "Rename and/or comment an address in the analysis database (IDA only).", &["path", "address"], json!({
            "path": path, "address": addr, "name": { "type": "string" }, "comment": { "type": "string" } })),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn at_most_eight_compact_tools_matching_the_dispatch_list() {
        let d = defs();
        assert!(d.len() <= 8);
        assert_eq!(
            d.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
            RE_TOOLS
        );
        let bytes: usize = d
            .iter()
            .map(|t| serde_json::to_string(t).unwrap().len())
            .sum();
        assert!(bytes < 3_000, "RE tool schemas are {bytes} bytes");
        assert!(d.iter().all(|t| t.description.len() < 110));
    }

    #[test]
    fn only_annotation_needs_caution() {
        use crate::domain::ai::tool_invoker::{classify_tool, ToolLevel};
        assert!(matches!(classify_tool("re_annotate"), ToolLevel::Caution));
        assert!(matches!(classify_tool("re_inspect"), ToolLevel::Safe));
    }
}
