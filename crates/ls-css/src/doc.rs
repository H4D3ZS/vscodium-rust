//! One parsed document: text, language, line table and structure tree.

use crate::scan::{scan, Lang, Node, Sheet, Span};
use crate::text::LineIndex;
use serde_json::Value;

pub struct Doc {
    pub text: String,
    pub lang: Lang,
    pub li: LineIndex,
    pub sheet: Sheet,
}

impl Doc {
    pub fn new(text: String, lang: Lang) -> Doc {
        let li = LineIndex::new(&text);
        let sheet = scan(&text, lang);
        Doc { text, lang, li, sheet }
    }

    pub fn range(&self, s: usize, e: usize) -> Value {
        self.li.range(&self.text, s, e)
    }

    pub fn span_range(&self, sp: Span) -> Value {
        self.range(sp.0, sp.1)
    }

    pub fn offset(&self, v: &Value) -> usize {
        let line = v["line"].as_u64().unwrap_or(0) as u32;
        let col = v["character"].as_u64().unwrap_or(0) as u32;
        self.li.offset(&self.text, line, col)
    }

    pub fn str(&self, sp: Span) -> &str {
        &self.text[sp.0..sp.1]
    }

    /// Names of at-rule ancestors (without `@`, lowercase) containing `off`.
    pub fn at_ancestors(&self, off: usize) -> Vec<String> {
        self.sheet
            .body_path(off)
            .iter()
            .filter(|n| n.kind == crate::scan::Kind::AtRule)
            .map(|n| self.str(n.head).trim_start_matches('@').to_ascii_lowercase())
            .collect()
    }

    pub fn node_name(&self, n: &Node) -> &str {
        self.str(n.head)
    }
}
