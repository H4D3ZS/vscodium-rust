use super::{get_word_at, LanguageServiceRegistry, PathBuf, CompletionItem, DiagnosticMarker};

#[test]
fn test_get_word_at_basic() {
    let line = "fn hello_world(x: u32) {";
    let (word, start, end) = get_word_at(line, 3).unwrap();
    assert_eq!(word, "hello_world");
    assert_eq!(start, 3);
    assert_eq!(end, 14);
}

#[test]
fn test_get_word_at_beginning() {
    let line = "fn main() {";
    let (word, _, _) = get_word_at(line, 0).unwrap();
    assert_eq!(word, "fn");
}

#[test]
fn test_get_word_at_non_ident() {
    let line = "  (  )  ";
    assert!(get_word_at(line, 2).is_none());
}

#[test]
fn test_keyword_hover_rust() {
    let registry = LanguageServiceRegistry::new();
    let lines = vec![
        "fn main() {".to_string(),
        "    let x = 42;".to_string(),
        "}".to_string(),
    ];
    let hover = registry.provide_hover(&lines, "rust", 0, 0, None).unwrap();
    assert!(hover.title.contains("keyword"));
    assert!(hover.signature.contains("fn"));
}

#[test]
fn test_symbol_definition_lookup() {
    let registry = LanguageServiceRegistry::new();
    let lines = vec![
        "/// Adds two numbers".to_string(),
        "fn add(a: i32, b: i32) -> i32 {".to_string(),
        "    a + b".to_string(),
        "}".to_string(),
        "".to_string(),
        "fn main() {".to_string(),
        "    let result = add(1, 2);".to_string(),
        "}".to_string(),
    ];
    let path = PathBuf::from("test.rs");
    let def = registry.find_definition(&lines, &path, 6, 17).unwrap();
    assert_eq!(def.row, 1);
    assert!(def.preview.contains("fn add"));
}

#[test]
fn test_hover_with_doc_comment() {
    let registry = LanguageServiceRegistry::new();
    let lines = vec![
        "/// Creates a new widget".to_string(),
        "fn create_widget() -> Widget {".to_string(),
        "    Widget::new()".to_string(),
        "}".to_string(),
        "".to_string(),
        "let w = create_widget();".to_string(),
    ];
    let hover = registry.provide_hover(&lines, "rust", 5, 10, None).unwrap();
    assert!(hover.docs.contains("Creates a new widget"));
}

#[test]
fn test_register_and_get_completions() {
    let mut registry = LanguageServiceRegistry::new();
    let items = vec![CompletionItem {
        label: "mySnippet".to_string(),
        kind: crate::completion::CompletionKind::Snippet,
        detail: "Custom snippet".to_string(),
        insert_text: "mySnippet()".to_string(),
        replace_start: None,
        docs: String::new(),
        source: "Snippets".to_string(),
    }];
    registry.register_snippets("rust", items);

    let results = registry.get_completions("rust", "myS", None, 0, 0);
    assert!(results.iter().any(|c| c.label == "mySnippet"));
}

#[test]
fn test_completions_empty_prefix() {
    let registry = LanguageServiceRegistry::new();
    let results = registry.get_completions("rust", "", None, 0, 0);
    // Should return all built-in Rust completions
    assert!(!results.is_empty());
}

#[test]
fn test_registry_diagnostics_merge() {
    let mut registry = LanguageServiceRegistry::new();
    let path = PathBuf::from("main.rs");
    let diags = vec![DiagnosticMarker {
        row: 10,
        start_col: 0,
        end_col: 5,
        message: "Unused variable".to_string(),
        severity: crate::decorations::DiagnosticSeverity::Warning,
        source: "test".to_string(),
    }];
    registry.set_diagnostics(path.clone(), diags);
    let retrieved = registry.get_diagnostics(&path);
    assert_eq!(retrieved.len(), 1);
    assert_eq!(retrieved[0].message, "Unused variable");
}

#[test]
fn test_find_references() {
    let registry = LanguageServiceRegistry::new();
    let lines = vec![
        "fn calculate_total() -> u64 {".to_string(),
        "    42".to_string(),
        "}".to_string(),
        "".to_string(),
        "let a = calculate_total();".to_string(),
        "let b = calculate_total() + 10;".to_string(),
    ];
    let path = PathBuf::from("src/calc.rs");
    let refs = registry.find_references(&lines, &path, 0, 8);
    assert_eq!(refs.len(), 3);
    assert_eq!(refs[0].row, 0);
    assert_eq!(refs[1].row, 4);
    assert_eq!(refs[2].row, 5);
    assert!(refs[1].preview.contains("calculate_total()"));
}

#[test]
fn test_document_symbols() {
    let registry = LanguageServiceRegistry::new();
    let lines = vec![
        "pub struct AppConfig {".to_string(),
        "    pub port: u16,".to_string(),
        "}".to_string(),
        "".to_string(),
        "pub fn start_server() {".to_string(),
        "}".to_string(),
        "".to_string(),
        "pub enum Status {".to_string(),
        "    Active,".to_string(),
        "}".to_string(),
    ];
    let path = PathBuf::from("src/server.rs");
    let symbols = registry.get_document_symbols(&lines, &path);
    assert_eq!(symbols.len(), 3);
    assert_eq!(symbols[0].name, "AppConfig");
    assert_eq!(
        symbols[0].kind,
        crate::lsp::SymbolKind::Struct
    );
    assert_eq!(symbols[1].name, "start_server");
    assert_eq!(
        symbols[1].kind,
        crate::lsp::SymbolKind::Function
    );
    assert_eq!(symbols[2].name, "Status");
    assert_eq!(
        symbols[2].kind,
        crate::lsp::SymbolKind::Enum
    );
}
