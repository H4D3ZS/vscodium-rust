//! Engine types -> LSP types.

use crate::complete::{CandKind, Candidate};
use crate::line_index::{LineIndex, Pos};
use crate::outline::{SymKind, Symbol};
use lsp_types::{
    CompletionItem, CompletionItemKind, CompletionItemTag, CompletionTextEdit, DocumentSymbol, InsertTextFormat, MarkupContent, MarkupKind,
    Position, Range, SymbolKind, TextEdit,
};

pub struct Text<'a> {
    pub text: &'a str,
    pub index: &'a LineIndex,
}

impl Text<'_> {
    pub fn position(&self, offset: usize) -> Position {
        let p = self.index.pos(self.text, offset);
        Position { line: p.line, character: p.character }
    }

    pub fn range(&self, (s, e): (usize, usize)) -> Range {
        Range { start: self.position(s), end: self.position(e) }
    }

    pub fn offset(&self, p: Position) -> usize {
        self.index.offset(self.text, Pos { line: p.line, character: p.character })
    }
}

pub fn markdown(s: String) -> MarkupContent {
    MarkupContent { kind: MarkupKind::Markdown, value: s }
}

pub fn completion_item(c: Candidate, t: &Text) -> CompletionItem {
    let kind = match c.kind {
        CandKind::Property => CompletionItemKind::PROPERTY,
        CandKind::Value => CompletionItemKind::VALUE,
        CandKind::Snippet => CompletionItemKind::SNIPPET,
    };
    CompletionItem {
        label: c.label.clone(),
        kind: Some(kind),
        detail: c.detail,
        documentation: c.doc.map(|d| lsp_types::Documentation::MarkupContent(markdown(d))),
        sort_text: Some(c.sort),
        filter_text: Some(c.label),
        insert_text_format: Some(if c.is_snippet { InsertTextFormat::SNIPPET } else { InsertTextFormat::PLAIN_TEXT }),
        text_edit: Some(CompletionTextEdit::Edit(TextEdit { range: t.range(c.range), new_text: c.insert })),
        tags: c.deprecated.then(|| vec![CompletionItemTag::DEPRECATED]),
        ..Default::default()
    }
}

fn symbol_kind(k: SymKind) -> SymbolKind {
    match k {
        SymKind::Object => SymbolKind::OBJECT,
        SymKind::Array => SymbolKind::ARRAY,
        SymKind::String => SymbolKind::STRING,
        SymKind::Number => SymbolKind::NUMBER,
        SymKind::Boolean => SymbolKind::BOOLEAN,
        SymKind::Null => SymbolKind::NULL,
    }
}

#[allow(deprecated)]
pub fn document_symbol(s: Symbol, t: &Text) -> DocumentSymbol {
    DocumentSymbol {
        name: if s.name.is_empty() { "\"\"".into() } else { s.name },
        detail: s.detail,
        kind: symbol_kind(s.kind),
        tags: None,
        deprecated: None,
        range: t.range(s.range),
        selection_range: t.range(s.selection),
        children: (!s.children.is_empty()).then(|| s.children.into_iter().map(|c| document_symbol(c, t)).collect()),
    }
}
