//! Completion sources behind one trait, plus the merge/rank step.
//!
//! LSP, extension-host, snippet and built-in items used to be concatenated and
//! filtered with `contains`, so an exact-prefix hit sorted wherever the server
//! happened to list it. `merge_and_rank` fixes the order and drops duplicates
//! (the first provider to produce a label wins, so callers pass LSP first).

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use super::completion::{CompletionItem, CompletionState};
use super::lsp::NativeLspClient;

/// Most items the popup ever shows; past this nobody scrolls.
pub const MAX_COMPLETIONS: usize = 60;

pub struct CompletionRequest<'a> {
    pub path: Option<&'a Path>,
    pub language: &'a str,
    pub row: usize,
    pub col: usize,
    /// Word being typed; empty right after `.` / `::`.
    pub prefix: &'a str,
}

pub trait CompletionProvider: Send + Sync {
    fn name(&self) -> &'static str;
    fn complete(&self, req: &CompletionRequest) -> Vec<CompletionItem>;
}

pub struct LspProvider(pub Arc<NativeLspClient>);

impl CompletionProvider for LspProvider {
    fn name(&self) -> &'static str {
        "lsp"
    }
    fn complete(&self, req: &CompletionRequest) -> Vec<CompletionItem> {
        match req.path {
            Some(p) => self.0.request_completions(p, req.row, req.col),
            None => Vec::new(),
        }
    }
}

pub struct SnippetProvider<'a>(pub &'a [CompletionItem]);

impl CompletionProvider for SnippetProvider<'_> {
    fn name(&self) -> &'static str {
        "snippets"
    }
    fn complete(&self, req: &CompletionRequest) -> Vec<CompletionItem> {
        self.0.iter().filter(|item| fuzzy_score(req.prefix, &item.label).is_some()).cloned().collect()
    }
}

/// Last-resort keywords, used only when nothing else answered.
pub struct BuiltinProvider;

impl CompletionProvider for BuiltinProvider {
    fn name(&self) -> &'static str {
        "built-in"
    }
    fn complete(&self, req: &CompletionRequest) -> Vec<CompletionItem> {
        match req.language.to_lowercase().as_str() {
            "rust" | "rs" => CompletionState::default_rust_completions(),
            _ => Vec::new(),
        }
    }
}

/// Fuzzy score of `label` against `prefix`; `None` means no match.
/// Higher is better. Case-sensitive prefix > case-insensitive prefix >
/// word-boundary hit > substring > in-order subsequence.
pub fn fuzzy_score(prefix: &str, label: &str) -> Option<u32> {
    if prefix.is_empty() {
        return Some(0);
    }
    let (p, l) = (prefix.to_lowercase(), label.to_lowercase());
    // Shorter labels win ties: `len` is bounded so the subtraction can't underflow.
    let len_bonus = 100u32.saturating_sub(label.chars().count().min(100) as u32);
    if label.starts_with(prefix) {
        return Some(1000 + len_bonus);
    }
    if l.starts_with(&p) {
        return Some(800 + len_bonus);
    }
    if let Some(idx) = l.find(&p) {
        // `find` gives a byte offset; word-boundary logic needs a char index.
        let cidx = l[..idx].chars().count();
        let boundary = cidx > 0 && {
            let prev = label.chars().nth(cidx - 1).unwrap_or(' ');
            !prev.is_alphanumeric() || label.chars().nth(cidx).is_some_and(char::is_uppercase)
        };
        return Some(if boundary { 600 } else { 400 } + len_bonus);
    }
    let mut it = l.chars();
    if p.chars().all(|c| it.any(|x| x == c)) {
        return Some(100 + len_bonus);
    }
    None
}

/// Merge provider batches (highest priority first), drop non-matches and
/// duplicate labels, rank by fuzzy score (stable, so provider order breaks
/// ties) and cap at `limit`.
pub fn merge_and_rank(
    prefix: &str,
    batches: Vec<Vec<CompletionItem>>,
    limit: usize,
) -> Vec<CompletionItem> {
    let mut seen = HashSet::new();
    let mut scored: Vec<(u32, CompletionItem)> = Vec::new();
    for item in batches.into_iter().flatten() {
        let Some(score) = fuzzy_score(prefix, &item.label) else {
            continue;
        };
        if seen.insert(item.label.clone()) {
            scored.push((score, item));
        }
    }
    scored.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    scored.into_iter().take(limit).map(|(_, i)| i).collect()
}

/// Run `providers` in order and merge. Built-ins are consulted only when every
/// earlier provider came back empty, so a live server is never padded with
/// generic keywords.
pub fn complete_with(
    providers: &[Box<dyn CompletionProvider + '_>],
    fallback: &dyn CompletionProvider,
    req: &CompletionRequest,
) -> Vec<CompletionItem> {
    let mut batches: Vec<Vec<CompletionItem>> = providers.iter().map(|p| p.complete(req)).collect();
    if batches.iter().all(Vec::is_empty) {
        batches.push(fallback.complete(req));
    }
    merge_and_rank(req.prefix, batches, MAX_COMPLETIONS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::completion::CompletionKind;

    fn item(label: &str, source: &str) -> CompletionItem {
        CompletionItem {
            label: label.into(),
            kind: CompletionKind::Function,
            detail: String::new(),
            insert_text: label.into(),
            replace_start: None,
            docs: String::new(),
            source: source.into(),
        }
    }

    struct Fixed(&'static str, Vec<CompletionItem>);
    impl CompletionProvider for Fixed {
        fn name(&self) -> &'static str {
            self.0
        }
        fn complete(&self, _: &CompletionRequest) -> Vec<CompletionItem> {
            self.1.clone()
        }
    }

    fn req(prefix: &str) -> CompletionRequest<'_> {
        CompletionRequest {
            path: None,
            language: "rust",
            row: 0,
            col: 0,
            prefix,
        }
    }

    #[test]
    fn exact_prefix_outranks_substring_and_subsequence() {
        let ranked = merge_and_rank(
            "fo",
            vec![vec![
                item("buffoon", "lsp"),
                item("f_o_x", "lsp"),
                item("format", "lsp"),
                item("Foo", "lsp"),
            ]],
            10,
        );
        let labels: Vec<_> = ranked.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(labels, ["format", "Foo", "buffoon", "f_o_x"]);
    }

    #[test]
    fn non_matches_are_dropped() {
        assert!(merge_and_rank("zzz", vec![vec![item("alpha", "lsp")]], 10).is_empty());
    }

    #[test]
    fn first_provider_wins_a_duplicate_label() {
        let ranked = merge_and_rank(
            "pri",
            vec![
                vec![item("println!", "LSP")],
                vec![item("println!", "Built-in")],
            ],
            10,
        );
        assert_eq!(ranked.len(), 1);
        assert_eq!(ranked[0].source, "LSP");
    }

    #[test]
    fn empty_prefix_keeps_provider_order() {
        let ranked = merge_and_rank("", vec![vec![item("b", "x"), item("a", "x")]], 10);
        assert_eq!(ranked[0].label, "b");
    }

    #[test]
    fn result_is_capped() {
        let many: Vec<_> = (0..200).map(|i| item(&format!("item{i}"), "x")).collect();
        assert_eq!(
            merge_and_rank("item", vec![many], MAX_COMPLETIONS).len(),
            MAX_COMPLETIONS
        );
    }

    #[test]
    fn builtin_fallback_only_when_providers_are_empty() {
        let fallback = BuiltinProvider;
        let live: Vec<Box<dyn CompletionProvider>> =
            vec![Box::new(Fixed("lsp", vec![item("foo", "LSP")]))];
        let out = complete_with(&live, &fallback, &req(""));
        assert!(
            out.iter().all(|i| i.source == "LSP"),
            "built-ins leaked in: {out:?}"
        );

        let dead: Vec<Box<dyn CompletionProvider>> = vec![Box::new(Fixed("lsp", vec![]))];
        let out = complete_with(&dead, &fallback, &req("fn"));
        assert!(out.iter().any(|i| i.label == "fn"));
    }

    #[test]
    fn multibyte_labels_do_not_panic() {
        assert_eq!(fuzzy_score("é", "café"), Some(400 + 96));
        assert!(fuzzy_score("日本", "日本語").is_some());
    }
}
