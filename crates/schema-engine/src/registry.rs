//! Schema document store: `$id` / anchor indexing and `$ref` resolution.

use crate::dialect::{for_each_subschema, pointer, Dialect};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use url::Url;

pub const MAX_DOCS: usize = 128;

#[derive(Default)]
pub struct Registry {
    docs: HashMap<String, Arc<Value>>,
    ids: HashMap<String, (String, String)>,
    anchors: HashMap<(String, String), (String, String)>,
    wanted: BTreeSet<String>,
    dialects: HashMap<String, Dialect>,
    pub uses_unevaluated: bool,
}

pub struct Resolved<'a> {
    pub schema: &'a Value,
    /// Base URI for resolving refs inside `schema`.
    pub base: String,
    /// Anchor name when reached through `$anchor` / `$dynamicAnchor`.
    pub anchor: Option<String>,
}

/// `base` + `reference` as an absolute URI string.
pub fn join(base: &str, reference: &str) -> String {
    match Url::parse(base) {
        Ok(b) => b.join(reference).map(String::from).unwrap_or_else(|_| reference.to_string()),
        Err(_) => reference.to_string(),
    }
}

pub fn split_fragment(uri: &str) -> (&str, &str) {
    uri.split_once('#').unwrap_or((uri, ""))
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        match hex {
            Some(v) => {
                out.push(v);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

impl Registry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn contains(&self, uri: &str) -> bool {
        let (u, _) = split_fragment(uri);
        self.docs.contains_key(u) || self.ids.contains_key(u)
    }

    pub fn len(&self) -> usize {
        self.docs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.docs.is_empty()
    }

    /// Store `doc` under `uri` and index everything addressable inside it.
    pub fn add(&mut self, uri: &str, doc: Value) -> Result<(), String> {
        self.add_with_dialect(uri, doc, Dialect::Draft2020)
    }

    /// Like [`add`](Self::add), with the dialect to assume when the document has no `$schema`.
    pub fn add_with_dialect(&mut self, uri: &str, doc: Value, default: Dialect) -> Result<(), String> {
        let uri = split_fragment(uri).0.to_string();
        if self.docs.len() >= MAX_DOCS && !self.docs.contains_key(&uri) {
            return Err("schema registry full".into());
        }
        let dialect = Dialect::of_schema(&doc).unwrap_or(default);
        self.dialects.insert(uri.clone(), dialect);
        let doc = Arc::new(doc);
        self.docs.insert(uri.clone(), doc.clone());
        self.index(&uri, &[], &doc, &uri, dialect);
        Ok(())
    }

    fn index(&mut self, doc_uri: &str, path: &[String], node: &Value, base: &str, d: Dialect) {
        let Some(obj) = node.as_object() else { return };
        let mut base = base.to_string();
        let here = pointer(path);
        let ignore_id = d.ref_overrides_siblings() && obj.contains_key("$ref");
        if let Some(id) = obj.get(d.id_keyword()).and_then(Value::as_str).filter(|_| !ignore_id) {
            if let Some(frag) = id.strip_prefix('#') {
                self.anchors.insert((base.clone(), frag.to_string()), (doc_uri.into(), here.clone()));
            } else {
                base = split_fragment(&join(&base, id)).0.to_string();
                self.ids.insert(base.clone(), (doc_uri.into(), here.clone()));
            }
        }
        for k in ["$anchor", "$dynamicAnchor"] {
            if let Some(a) = obj.get(k).and_then(Value::as_str) {
                self.anchors.insert((base.clone(), a.to_string()), (doc_uri.into(), here.clone()));
            }
        }
        if obj.contains_key("unevaluatedProperties") || obj.contains_key("unevaluatedItems") {
            self.uses_unevaluated = true;
        }
        for k in ["$ref", "$dynamicRef"] {
            if let Some(r) = obj.get(k).and_then(Value::as_str) {
                let abs = join(&base, r);
                let target = split_fragment(&abs).0.to_string();
                if target.starts_with("http") || (target.starts_with("file:") && doc_uri.starts_with("file:")) {
                    self.wanted.insert(target);
                }
            }
        }
        let mut subs = Vec::new();
        for_each_subschema(node, &mut |seg, v| subs.push((seg, v)));
        for (seg, v) in subs {
            let mut p = path.to_vec();
            p.extend(seg);
            self.index(doc_uri, &p, v, &base, d);
        }
    }

    /// Remote documents referenced but not yet loaded (drains the list).
    pub fn take_wanted(&mut self) -> Vec<String> {
        let all = std::mem::take(&mut self.wanted);
        all.into_iter().filter(|u| !self.contains(u)).collect()
    }

    pub fn resolve<'a>(&'a self, base: &str, reference: &str) -> Option<Resolved<'a>> {
        let full = join(base, reference);
        let (uri, frag) = split_fragment(&full);
        let (doc_uri, ptr) = match self.docs.get(uri) {
            Some(_) => (uri.to_string(), String::new()),
            None => self.ids.get(uri).cloned()?,
        };
        let doc = self.docs.get(&doc_uri)?;
        let frag = percent_decode(frag);
        let (path, anchor) = if frag.is_empty() {
            (ptr, None)
        } else if frag.starts_with('/') {
            (format!("{ptr}{frag}"), None)
        } else {
            let (d, p) = self.anchors.get(&(uri.to_string(), frag.clone()))?;
            return Some(Resolved { schema: self.docs.get(d)?.pointer(p)?, base: self.base_for(d, p), anchor: Some(frag) });
        };
        let schema = if path.is_empty() { doc.as_ref() } else { doc.pointer(&path)? };
        Some(Resolved { schema, base: self.base_for(&doc_uri, &path), anchor })
    }

    /// Base URI in force just outside the schema at `path` (its own `$id` excluded).
    fn base_for(&self, doc_uri: &str, path: &str) -> String {
        let Some(doc) = self.docs.get(doc_uri) else { return doc_uri.to_string() };
        let d = self.dialects.get(doc_uri).copied().unwrap_or(Dialect::Draft2020);
        let mut base = doc_uri.to_string();
        let mut node: &Value = doc;
        let segs: Vec<String> = path.split('/').skip(1).map(|s| s.replace("~1", "/").replace("~0", "~")).collect();
        for seg in &segs {
            if let Some(id) = own_id(node, d) {
                base = split_fragment(&join(&base, id)).0.to_string();
            }
            node = match node {
                Value::Object(m) => match m.get(seg) {
                    Some(v) => v,
                    None => return base,
                },
                Value::Array(a) => match seg.parse::<usize>().ok().and_then(|i| a.get(i)) {
                    Some(v) => v,
                    None => return base,
                },
                _ => return base,
            };
        }
        base
    }

    /// Resource base URI reachable from `uri` (follows `$id` aliases).
    pub fn doc_for(&self, uri: &str) -> Option<&Value> {
        let (u, _) = split_fragment(uri);
        if let Some(d) = self.docs.get(u) {
            return Some(d.as_ref());
        }
        let (d, p) = self.ids.get(u)?;
        self.docs.get(d)?.pointer(p)
    }
}

fn own_id(node: &Value, d: Dialect) -> Option<&str> {
    let o = node.as_object()?;
    if d.ref_overrides_siblings() && o.contains_key("$ref") {
        return None;
    }
    o.get(d.id_keyword()).and_then(Value::as_str).filter(|i| !i.starts_with('#'))
}
