//! Lexical helpers: BM25 tokenizer and ranking, definition detection, embedder-id parsing.

use std::collections::HashMap;

/// Parse a dense-embedder id of the form `"{tag}:{model}-d{dim}"` into
/// `(tag, model)`. Returns `None` for ids that are not `tag:...` — in
/// particular the lexical `hash-*` ids, which carry no colon. The
/// `-d{dim}` suffix is stripped from the model using the LAST `-d`, so a
/// model name that itself contains `-d` (e.g. `text-embedding-3-large`,
/// `e5-dense`) survives intact.
pub(super) fn parse_dense_embedder_id(id: &str) -> Option<(&str, &str)> {
    let (tag, rest) = id.split_once(':')?;
    let model = rest.rsplit_once("-d").map(|(m, _)| m).unwrap_or(rest);
    Some((tag, model))
}

/// Okapi BM25 over pre-tokenized chunks: every chunk id with its score for
/// `q_terms`, best first. Rare query terms dominate through the IDF factor.
pub(super) fn bm25_rank(q_terms: &[String], chunk_toks: &[(u64, Vec<String>)]) -> Vec<(f32, u64)> {
    const K1: f64 = 1.5;
    const B: f64 = 0.75;
    let n_docs = chunk_toks.len().max(1) as f64;
    let avgdl = (chunk_toks.iter().map(|(_, t)| t.len()).sum::<usize>() as f64 / n_docs).max(1.0);
    let df: HashMap<&str, f64> = q_terms
        .iter()
        .map(|term| {
            let d = chunk_toks.iter().filter(|(_, t)| t.iter().any(|w| w == term)).count();
            (term.as_str(), d as f64)
        })
        .collect();
    let mut scored: Vec<(f32, u64)> = chunk_toks
        .iter()
        .map(|(id, toks)| {
            let dl = toks.len() as f64;
            let mut score = 0.0f64;
            for term in q_terms {
                let tf = toks.iter().filter(|w| *w == term).count() as f64;
                if tf == 0.0 {
                    continue;
                }
                let d = df[term.as_str()];
                let idf = ((n_docs - d + 0.5) / (d + 0.5) + 1.0).ln();
                score += idf * (tf * (K1 + 1.0)) / (tf + K1 * (1.0 - B + B * dl / avgdl));
            }
            (score as f32, *id)
        })
        .collect();
    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    scored
}

/// Lowercase alphanumeric tokens (splitting on non-word chars and `_`),
/// for the BM25 lexical channel. Deliberately simple + self-consistent
/// between query and chunk — BM25 only needs matching tokenization, not
/// the embedder's subword scheme.
pub(super) fn bm25_tokenize(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric() && c != '_')
        .flat_map(|w| w.split('_'))
        .filter(|w| !w.is_empty())
        .map(|w| w.to_lowercase())
        .collect()
}

#[inline]
fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// True if `line_lower` (already lowercased) *defines* the symbol `sym`
/// (also lowercase): a declaration keyword immediately before it, or an
/// assignment/field (`sym =` / `sym:`) immediately after. Language-agnostic
/// and deliberately conservative — this is the Stage-2 def/usage signal
/// that BM25 cannot give (a definition vs one of many usages), without the
/// weight of full tree-sitter grammars. Matches only at word boundaries.
fn line_defines(line_lower: &str, sym: &str) -> bool {
    const DEF_KW: &[&str] = &[
        "fn", "def", "struct", "enum", "trait", "class", "type", "interface",
        "function", "const", "let", "var", "static", "impl", "mod", "macro",
    ];
    if sym.is_empty() {
        return false;
    }
    let bytes = line_lower.as_bytes();
    let mut from = 0usize;
    while let Some(rel) = line_lower[from..].find(sym) {
        let idx = from + rel;
        let end = idx + sym.len();
        let bound_before = idx == 0 || !is_word_byte(bytes[idx - 1]);
        let bound_after = end >= bytes.len() || !is_word_byte(bytes[end]);
        if bound_before && bound_after {
            // preceding word a declaration keyword?
            let prev = line_lower[..idx]
                .trim_end()
                .rsplit(|c: char| !c.is_alphanumeric() && c != '_')
                .next()
                .unwrap_or("");
            if DEF_KW.contains(&prev) {
                return true;
            }
            // immediately assigned or a typed field?
            let after = line_lower[end..].trim_start();
            if after.starts_with('=') && !after.starts_with("==") {
                return true;
            }
            if after.starts_with(':') && !after.starts_with("::") {
                return true;
            }
        }
        from = end;
    }
    false
}

/// True if any line of `text` defines `sym` (case-insensitive on both).
pub(super) fn chunk_defines(text: &str, sym_lower: &str) -> bool {
    text.lines().any(|l| line_defines(&l.to_lowercase(), sym_lower))
}

#[cfg(test)]
mod defines_tests {
    use super::{chunk_defines, line_defines};

    #[test]
    fn detects_assignments_and_declarations() {
        assert!(line_defines("kvtype=\"${kvtype:-q4_0}\"", "kvtype")); // shell assign
        assert!(line_defines("    let dim: usize = 5;", "dim")); // rust let + kw
        assert!(line_defines("def process_orders(orders):", "process_orders")); // python def
        assert!(line_defines("const lex_gate_bm25: f32 = 2.5;", "lex_gate_bm25"));
    }

    #[test]
    fn ignores_usages_and_equality() {
        assert!(!line_defines("total = kvtype + 1", "kvtype")); // usage on RHS
        assert!(!line_defines("if kvtype == q4", "kvtype")); // equality, not assign
        assert!(!line_defines("self::kvtype", "kvtype")); // path, not field
        assert!(!line_defines("kvtypes_map = {}", "kvtype")); // not a word boundary
    }

    #[test]
    fn chunk_scans_all_lines_case_insensitively() {
        let text = "line one\n  KVTYPE = \"q4_0\"\nlast line";
        assert!(chunk_defines(text, "kvtype"));
        assert!(!chunk_defines("just a mention of kvtype here", "kvtype"));
    }
}

#[cfg(test)]
mod bm25_tokenize_tests {
    use super::bm25_tokenize as t;

    #[test]
    fn splits_on_non_word_and_underscore_and_lowercases() {
        assert_eq!(t("KV_cache q4_0"), vec!["kv", "cache", "q4", "0"]);
        assert_eq!(t("KVTYPE=\"${KVTYPE:-q4_0}\""), vec!["kvtype", "kvtype", "q4", "0"]);
    }
}

#[cfg(test)]
mod parse_id_tests {
    use super::parse_dense_embedder_id as p;

    #[test]
    fn strips_dim_suffix_even_with_hyphenated_model_names() {
        assert_eq!(p("lemonade:Qwen3-Embedding-0.6B-GGUF-d1024"),
                   Some(("lemonade", "Qwen3-Embedding-0.6B-GGUF")));
        assert_eq!(p("openai:text-embedding-3-large-d3072"),
                   Some(("openai", "text-embedding-3-large")));
        assert_eq!(p("ollama:e5-dense-d768"), Some(("ollama", "e5-dense")));
    }

    #[test]
    fn lexical_hash_ids_are_not_dense() {
        assert_eq!(p("hash-v1-d1536"), None);
        assert_eq!(p("hash-v2-d256"), None);
    }
}
