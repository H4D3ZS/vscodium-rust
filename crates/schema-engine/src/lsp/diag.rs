//! Diagnostics: syntax, duplicate keys, schema problems.

use super::convert::Text;
use super::server::{Doc, State};
use super::{MAX_DIAGNOSTICS, MAX_DOC_BYTES};
use crate::assoc::SchemaRef;
use crate::ast::duplicate_keys;
use crate::engine::LoadedSchema;
use crate::validate::{validate, Options, Severity};
use lsp_types::{Diagnostic, DiagnosticSeverity, NumberOrString, PublishDiagnosticsParams, Uri};
use std::str::FromStr;

impl State {
    pub(super) fn schema_for(&self, doc: &Doc) -> Option<SchemaRef> {
        let declared = self.lang.declared_schema(&doc.text, &doc.path);
        self.assoc.resolve(&doc.path, doc.parsed.roots.first(), declared.as_deref())
    }

    /// The loaded schema, or `None` while a background load is in flight.
    pub(super) fn ensure_loaded(&mut self, r: &SchemaRef) -> Option<Result<LoadedSchema, String>> {
        if self.engine.is_loaded(r) {
            return Some(self.engine.load(r));
        }
        if self.loading.insert(r.uri.clone()) {
            let (engine, r2, tx) = (self.engine.clone(), r.clone(), self.internal.clone());
            std::thread::spawn(move || {
                let _ = engine.load(&r2);
                let _ = tx.send(super::server::Internal::Loaded(r2.uri));
            });
        }
        None
    }

    pub(super) fn diagnostics(&mut self, uri: &str) -> Vec<Diagnostic> {
        let Some(doc) = self.docs.get(uri) else { return Vec::new() };
        let source = format!("vscodium-{}-ls", self.lang.name());
        let t = Text { text: &doc.text, index: &doc.index };
        let mk = |range: (usize, usize), sev: DiagnosticSeverity, msg: String, code: Option<&str>| Diagnostic {
            range: t.range(range),
            severity: Some(sev),
            code: code.map(|c| NumberOrString::String(c.to_string())),
            source: Some(source.clone()),
            message: msg,
            ..Default::default()
        };
        if doc.too_large {
            let msg = format!("File is larger than {} MiB: language features are disabled.", MAX_DOC_BYTES >> 20);
            return vec![mk((0, 0), DiagnosticSeverity::WARNING, msg, None)];
        }
        let mut out: Vec<Diagnostic> = doc.parsed.errors.iter().map(|e| mk((e.start, e.end), DiagnosticSeverity::ERROR, e.message.clone(), Some("syntax"))).collect();
        out.extend(doc.parsed.warnings.iter().map(|e| mk((e.start, e.end), DiagnosticSeverity::WARNING, e.message.clone(), Some("syntax"))));
        let mut dups = Vec::new();
        doc.parsed.roots.iter().for_each(|r| duplicate_keys(r, 100, &mut dups));
        out.extend(dups.into_iter().map(|(s, e, k)| mk((s, e), DiagnosticSeverity::WARNING, format!("Duplicate object key \"{k}\""), Some("duplicateKey"))));
        let blocked = !doc.parsed.errors.is_empty() && !self.lang.validate_despite_errors();
        let schema = if self.cfg.validate && !blocked { self.schema_for(doc) } else { None };
        let Some(sref) = schema else { return truncate(out) };
        let loaded = self.ensure_loaded(&sref);
        let Some(doc) = self.docs.get(uri) else { return out };
        let t = Text { text: &doc.text, index: &doc.index };
        match loaded {
            Some(Ok(l)) => {
                let opts = Options { collect_matches: false, max_problems: MAX_DIAGNOSTICS, check_formats: true };
                for root in &doc.parsed.roots {
                    let Some(rep) = validate(&l.registry, &l.uri, root, &opts) else { continue };
                    for p in rep.problems {
                        let sev = if p.severity == Severity::Error { DiagnosticSeverity::ERROR } else { DiagnosticSeverity::WARNING };
                        out.push(Diagnostic {
                            range: t.range((p.start, p.end)),
                            severity: Some(sev),
                            code: Some(NumberOrString::String(p.code.to_string())),
                            source: Some(source.clone()),
                            message: p.message,
                            ..Default::default()
                        });
                    }
                }
            }
            Some(Err(e)) => {
                let msg = format!("Unable to load schema from '{}': {e}", sref.uri);
                out.push(Diagnostic { range: t.range((0, 0)), severity: Some(DiagnosticSeverity::WARNING), source: Some(source), message: msg, ..Default::default() });
            }
            None => {}
        }
        truncate(out)
    }

    pub(super) fn publish(&mut self, uri: &str) {
        let diagnostics = self.diagnostics(uri);
        let Ok(u) = Uri::from_str(uri) else { return };
        let params = PublishDiagnosticsParams { uri: u, diagnostics, version: None };
        let n = lsp_server::Notification::new("textDocument/publishDiagnostics".into(), params);
        let _ = self.out.send(lsp_server::Message::Notification(n));
    }

    pub(super) fn republish_all(&mut self) {
        let uris: Vec<String> = self.docs.keys().cloned().collect();
        uris.iter().for_each(|u| self.publish(u));
    }
}

fn truncate(mut v: Vec<Diagnostic>) -> Vec<Diagnostic> {
    v.truncate(MAX_DIAGNOSTICS);
    v
}
