//! One open HTML document: text, parse tree and the virtual style document.

use crate::embedded::{regions, style_doc, Region};
use crate::parse::{parse, Element, Parsed, Span};
use ls_css::doc::Doc as CssDoc;
use ls_css::text::LineIndex;
use serde_json::{json, Value};

pub struct HtmlDoc {
    pub text: String,
    pub li: LineIndex,
    pub parsed: Parsed,
    pub regions: Vec<Region>,
    /// All `<style>` content, blanked elsewhere so offsets are identical.
    pub css: Option<CssDoc>,
}

impl HtmlDoc {
    pub fn new(text: String) -> HtmlDoc {
        let li = LineIndex::new(&text);
        let parsed = parse(&text);
        let regions = regions(&parsed, &text);
        let css = style_doc(&text, &regions);
        HtmlDoc { text, li, parsed, regions, css }
    }

    pub fn range(&self, s: usize, e: usize) -> Value {
        self.li.range(&self.text, s, e)
    }

    pub fn span_range(&self, sp: Span) -> Value {
        self.range(sp.0, sp.1)
    }

    pub fn offset(&self, pos: &Value) -> usize {
        let line = pos["line"].as_u64().unwrap_or(0) as u32;
        let col = pos["character"].as_u64().unwrap_or(0) as u32;
        self.li.offset(&self.text, line, col)
    }

    pub fn str(&self, sp: Span) -> &str {
        &self.text[sp.0..sp.1]
    }

    pub fn position(&self, off: usize) -> Value {
        let (line, character) = self.li.position(&self.text, off);
        json!({"line": line, "character": character})
    }

    /// Region of `language` containing `off` (inclusive bounds).
    pub fn region_at(&self, off: usize, language: &str) -> Option<&Region> {
        self.regions.iter().find(|r| r.language == language && off >= r.span.0 && off <= r.span.1)
    }

    /// Open (unclosed) ancestors of `off`, outermost first.
    pub fn ancestors(&self, off: usize) -> Vec<&Element> {
        let mut out = Vec::new();
        let mut level = &self.parsed.roots;
        loop {
            let hit = level.iter().find(|e| {
                let content_end = e.end_tag.as_ref().map_or(e.end, |t| t.start);
                e.tag_closed && off >= e.start_tag_end && off <= content_end
            });
            match hit {
                Some(e) => {
                    out.push(e);
                    level = &e.children;
                }
                None => return out,
            }
        }
    }
}
