use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// Resolve conventional external Rust module declarations to workspace files.
/// Report both the declaration and the resolved filename so the caller can
/// distinguish a fact in source from a derived relationship.
pub(super) fn resolve_declarations<'a>(
    source_path: &Path,
    source: &str,
    files: &'a BTreeSet<PathBuf>,
) -> Vec<(usize, &'a Path)> {
    let Some(parent) = source_path.parent() else {
        return Vec::new();
    };
    let Some(stem) = source_path.file_stem().and_then(|stem| stem.to_str()) else {
        return Vec::new();
    };
    let directory = if matches!(stem, "lib" | "main" | "mod") {
        parent.to_owned()
    } else {
        parent.join(stem)
    };
    let mut parser = tree_sitter::Parser::new();
    if parser
        .set_language(&tree_sitter_rust::LANGUAGE.into())
        .is_err()
    {
        return Vec::new();
    }
    let Some(tree) = parser.parse(source, None) else {
        return Vec::new();
    };
    let root = tree.root_node();
    let mut cursor = root.walk();
    let mut results = Vec::new();
    let mut attributed = false;
    for node in root.named_children(&mut cursor) {
        match node.kind() {
            "attribute_item" => attributed = true,
            "line_comment" | "block_comment" => {}
            _ => {
                if !attributed
                    && node.kind() == "mod_item"
                    && node.child_by_field_name("body").is_none()
                {
                    if let Some(name) = node
                        .child_by_field_name("name")
                        .and_then(|name| source.get(name.byte_range()))
                    {
                        let name = name.strip_prefix("r#").unwrap_or(name);
                        let flat = files.get(&directory.join(format!("{name}.rs")));
                        let nested = files.get(&directory.join(name).join("mod.rs"));
                        if let (Some(target), None) | (None, Some(target)) = (flat, nested) {
                            results.push((node.start_position().row + 1, target.as_path()));
                        }
                    }
                }
                attributed = false;
            }
        }
        if results.len() == super::MAX_RELATIONSHIPS {
            break;
        }
    }
    results
}
