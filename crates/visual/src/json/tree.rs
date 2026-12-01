//! Compact JSON arena: nodes are indices into flat vectors, text lives in one
//! pool. Built by a streaming serde visitor so no `serde_json::Value` is ever
//! materialised.

use serde::de::{DeserializeSeed, Deserializer, Error as _, MapAccess, SeqAccess, Visitor};
use std::collections::HashSet;
use std::fmt;

pub const MAX_JSON_BYTES: usize = 50 * 1024 * 1024;
/// Bounds arena memory (~40 B/node) independently of the byte cap.
pub const MAX_NODES: usize = 2_000_000;
/// Cap on rows produced for the virtualised tree.
pub const MAX_VISIBLE_ROWS: usize = 100_000;

pub type NodeId = u32;
const NONE: u32 = u32::MAX;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Null,
    Bool(bool),
    Number,
    String,
    Array,
    Object,
}

impl Kind {
    pub fn is_container(self) -> bool {
        matches!(self, Kind::Array | Kind::Object)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    TooLarge { bytes: usize },
    Syntax { line: usize, col: usize, message: String },
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParseError::TooLarge { bytes } => {
                write!(f, "JSON is {} MB; the limit is {} MB", bytes >> 20, MAX_JSON_BYTES >> 20)
            }
            ParseError::Syntax { line, col, message } => write!(f, "{line}:{col}: {message}"),
        }
    }
}

#[derive(Clone, Copy)]
struct Node {
    kind: Kind,
    parent: u32,
    next: u32,
    first: u32,
    last: u32,
    count: u32,
    /// Object member name span, or (array index, `NONE`) for array elements.
    key_off: u32,
    key_len: u32,
    /// Primitive text span.
    val_off: u32,
    val_len: u32,
}

pub struct Tree {
    nodes: Vec<Node>,
    pool: String,
}

#[derive(Clone, Copy)]
enum Key<'a> {
    Root,
    Name(&'a str),
    Index(u32),
}

struct Builder {
    nodes: Vec<Node>,
    pool: String,
}

impl Builder {
    fn text(&mut self, s: &str) -> Result<(u32, u32), String> {
        let off = u32::try_from(self.pool.len()).map_err(|_| "text pool overflow".to_string())?;
        self.pool.push_str(s);
        Ok((off, s.len() as u32))
    }

    fn push(&mut self, kind: Kind, parent: u32, key: Key, val: &str) -> Result<u32, String> {
        if self.nodes.len() >= MAX_NODES {
            return Err(format!("more than {MAX_NODES} nodes"));
        }
        let (key_off, key_len) = match key {
            Key::Root => (0, NONE),
            Key::Name(s) => self.text(s)?,
            Key::Index(i) => (i, NONE),
        };
        let (val_off, val_len) = if val.is_empty() { (0, 0) } else { self.text(val)? };
        let id = self.nodes.len() as u32;
        self.nodes.push(Node {
            kind, parent, next: NONE, first: NONE, last: NONE, count: 0,
            key_off, key_len, val_off, val_len,
        });
        if parent != NONE {
            let p = parent as usize;
            let prev = self.nodes[p].last;
            if prev == NONE {
                self.nodes[p].first = id;
            } else {
                self.nodes[prev as usize].next = id;
            }
            self.nodes[p].last = id;
            self.nodes[p].count += 1;
        }
        Ok(id)
    }
}

struct Seed<'a> {
    b: &'a mut Builder,
    parent: u32,
    key: Key<'a>,
}

impl<'de> DeserializeSeed<'de> for Seed<'_> {
    type Value = ();
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Seed<'_> {
    type Value = ();
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("any JSON value")
    }
    fn visit_unit<E: serde::de::Error>(self) -> Result<(), E> {
        self.b.push(Kind::Null, self.parent, self.key, "").map(drop).map_err(E::custom)
    }
    fn visit_bool<E: serde::de::Error>(self, v: bool) -> Result<(), E> {
        self.b.push(Kind::Bool(v), self.parent, self.key, "").map(drop).map_err(E::custom)
    }
    fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<(), E> {
        self.b.push(Kind::Number, self.parent, self.key, &v.to_string()).map(drop).map_err(E::custom)
    }
    fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<(), E> {
        self.b.push(Kind::Number, self.parent, self.key, &v.to_string()).map(drop).map_err(E::custom)
    }
    fn visit_f64<E: serde::de::Error>(self, v: f64) -> Result<(), E> {
        self.b.push(Kind::Number, self.parent, self.key, &v.to_string()).map(drop).map_err(E::custom)
    }
    fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<(), E> {
        // Empty strings are stored as zero-length spans, still `Kind::String`.
        self.b.push(Kind::String, self.parent, self.key, v).map(drop).map_err(E::custom)
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
        let id = self.b.push(Kind::Array, self.parent, self.key, "").map_err(A::Error::custom)?;
        let mut i = 0u32;
        while seq.next_element_seed(Seed { b: &mut *self.b, parent: id, key: Key::Index(i) })?.is_some() {
            i += 1;
        }
        Ok(())
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        let id = self.b.push(Kind::Object, self.parent, self.key, "").map_err(A::Error::custom)?;
        while let Some(k) = map.next_key::<String>()? {
            map.next_value_seed(Seed { b: &mut *self.b, parent: id, key: Key::Name(&k) })?;
        }
        Ok(())
    }
}

impl Tree {
    /// Parse with the size cap and node cap. Serde's recursion limit bounds depth.
    pub fn parse(src: &str) -> Result<Tree, ParseError> {
        if src.len() > MAX_JSON_BYTES {
            return Err(ParseError::TooLarge { bytes: src.len() });
        }
        let mut b = Builder { nodes: Vec::new(), pool: String::new() };
        let mut de = serde_json::Deserializer::from_str(src);
        let res = Seed { b: &mut b, parent: NONE, key: Key::Root }.deserialize(&mut de).and_then(|()| de.end());
        res.map_err(|e| ParseError::Syntax { line: e.line(), col: e.column(), message: e.to_string() })?;
        b.nodes.shrink_to_fit();
        b.pool.shrink_to_fit();
        Ok(Tree { nodes: b.nodes, pool: b.pool })
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
    pub fn root(&self) -> NodeId {
        0
    }
    pub fn kind(&self, id: NodeId) -> Kind {
        self.nodes[id as usize].kind
    }
    pub fn child_count(&self, id: NodeId) -> usize {
        self.nodes[id as usize].count as usize
    }
    pub fn parent(&self, id: NodeId) -> Option<NodeId> {
        Some(self.nodes[id as usize].parent).filter(|p| *p != NONE)
    }
    /// Member name for object children.
    pub fn key(&self, id: NodeId) -> Option<&str> {
        let n = &self.nodes[id as usize];
        (n.key_len != NONE && n.parent != NONE).then(|| self.span(n.key_off, n.key_len))
    }
    /// Element index for array children.
    pub fn index(&self, id: NodeId) -> Option<u32> {
        let n = &self.nodes[id as usize];
        (n.key_len == NONE && n.parent != NONE).then_some(n.key_off)
    }
    fn span(&self, off: u32, len: u32) -> &str {
        &self.pool[off as usize..(off + len) as usize]
    }
    /// Display text of a primitive (`""` for containers).
    pub fn value_text(&self, id: NodeId) -> &str {
        let n = &self.nodes[id as usize];
        match n.kind {
            Kind::Null => "null",
            Kind::Bool(true) => "true",
            Kind::Bool(false) => "false",
            Kind::Number | Kind::String => self.span(n.val_off, n.val_len),
            Kind::Array | Kind::Object => "",
        }
    }
    pub fn children(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        let mut cur = self.nodes[id as usize].first;
        std::iter::from_fn(move || {
            (cur != NONE).then(|| {
                let c = cur;
                cur = self.nodes[c as usize].next;
                c
            })
        })
    }
    /// Distance from the root.
    pub fn depth(&self, id: NodeId) -> usize {
        std::iter::successors(self.parent(id), |p| self.parent(*p)).count()
    }
    /// Root-to-parent chain, for revealing a search hit.
    pub fn ancestors(&self, id: NodeId) -> Vec<NodeId> {
        std::iter::successors(self.parent(id), |p| self.parent(*p)).collect()
    }

    /// `{3}` / `[5]` for containers, the value for primitives (strings quoted,
    /// truncated to `max` chars).
    pub fn summary(&self, id: NodeId, max: usize) -> String {
        match self.kind(id) {
            Kind::Object => format!("{{{}}}", self.child_count(id)),
            Kind::Array => format!("[{}]", self.child_count(id)),
            Kind::String => format!("\"{}\"", truncate(self.value_text(id), max)),
            _ => truncate(self.value_text(id), max),
        }
    }

    /// `$.a[3].b`; names that are not plain identifiers use `["..."]`.
    pub fn path(&self, id: NodeId) -> String {
        let mut parts = Vec::new();
        let mut cur = id;
        while let Some(p) = self.parent(cur) {
            parts.push(match (self.key(cur), self.index(cur)) {
                (Some(k), _) if is_ident(k) => format!(".{k}"),
                (Some(k), _) => format!("[{:?}]", k),
                (None, Some(i)) => format!("[{i}]"),
                _ => String::new(),
            });
            cur = p;
        }
        parts.push("$".into());
        parts.iter().rev().cloned().collect()
    }

    /// Pretty JSON of a subtree, cut off at `max_bytes` (with a trailing `…`).
    pub fn to_json(&self, id: NodeId, max_bytes: usize) -> String {
        let mut out = String::new();
        self.write(id, 0, max_bytes, &mut out);
        if out.len() >= max_bytes {
            out.truncate(floor_boundary(&out, max_bytes));
            out.push('…');
        }
        out
    }

    fn write(&self, id: NodeId, indent: usize, max: usize, out: &mut String) {
        if out.len() >= max {
            return;
        }
        match self.kind(id) {
            Kind::String => out.push_str(&serde_json::to_string(self.value_text(id)).unwrap_or_default()),
            Kind::Array | Kind::Object => {
                let obj = self.kind(id) == Kind::Object;
                out.push(if obj { '{' } else { '[' });
                for (n, c) in self.children(id).enumerate() {
                    out.push_str(if n == 0 { "\n" } else { ",\n" });
                    out.push_str(&"  ".repeat(indent + 1));
                    if let (true, Some(k)) = (obj, self.key(c)) {
                        out.push_str(&serde_json::to_string(k).unwrap_or_default());
                        out.push_str(": ");
                    }
                    self.write(c, indent + 1, max, out);
                    if out.len() >= max {
                        return;
                    }
                }
                if self.child_count(id) > 0 {
                    out.push('\n');
                    out.push_str(&"  ".repeat(indent));
                }
                out.push(if obj { '}' } else { ']' });
            }
            _ => out.push_str(self.value_text(id)),
        }
    }

    /// Containers shallower than `depth`, breadth first, at most `cap` of them.
    pub fn default_expanded(&self, depth: usize, cap: usize) -> HashSet<NodeId> {
        let mut set = HashSet::new();
        if self.is_empty() {
            return set;
        }
        let mut queue = std::collections::VecDeque::from([(0u32, 0usize)]);
        while let Some((id, d)) = queue.pop_front() {
            if d >= depth || set.len() >= cap || !self.kind(id).is_container() {
                continue;
            }
            set.insert(id);
            queue.extend(self.children(id).map(|c| (c, d + 1)));
        }
        set
    }
}

fn is_ident(s: &str) -> bool {
    let mut ch = s.chars();
    ch.next().is_some_and(|c| c.is_alphabetic() || c == '_' || c == '$')
        && ch.all(|c| c.is_alphanumeric() || c == '_' || c == '$')
}

fn floor_boundary(s: &str, mut i: usize) -> usize {
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        s.chars().take(max).chain(std::iter::once('…')).collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VisibleRow {
    pub id: NodeId,
    pub depth: u16,
}

/// Rows of the expanded tree in document order (iterative; capped at
/// [`MAX_VISIBLE_ROWS`], the bool is `true` when rows were dropped).
pub fn flatten_visible(tree: &Tree, expanded: &HashSet<NodeId>) -> (Vec<VisibleRow>, bool) {
    let mut rows = Vec::new();
    if tree.is_empty() {
        return (rows, false);
    }
    let mut stack = vec![(0u32, 0u16)];
    while let Some((id, depth)) = stack.pop() {
        if rows.len() >= MAX_VISIBLE_ROWS {
            return (rows, true);
        }
        rows.push(VisibleRow { id, depth });
        if tree.kind(id).is_container() && expanded.contains(&id) {
            let kids: Vec<_> = tree.children(id).collect();
            stack.extend(kids.into_iter().rev().map(|c| (c, depth.saturating_add(1))));
        }
    }
    (rows, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = r#"{"a":[1,{"b":"x y","c d":null}],"e":{"f":true,"g":1.5},"":""}"#;

    #[test]
    fn parses_nested_and_navigates() {
        let t = Tree::parse(DOC).unwrap();
        assert_eq!(t.kind(0), Kind::Object);
        assert_eq!(t.child_count(0), 3);
        let a = t.children(0).next().unwrap();
        assert_eq!(t.key(a), Some("a"));
        let obj = t.children(a).nth(1).unwrap();
        let b = t.children(obj).next().unwrap();
        assert_eq!(t.path(b), "$.a[1].b");
        assert_eq!(t.path(t.children(obj).nth(1).unwrap()), "$.a[1][\"c d\"]");
        assert_eq!(t.value_text(b), "x y");
        assert_eq!(t.summary(a, 10), "[2]");
        assert_eq!(t.ancestors(b), vec![obj, a, 0]);
        assert_eq!(t.depth(b), 3);
    }

    #[test]
    fn rejects_invalid_and_oversized() {
        assert!(matches!(Tree::parse("{\"a\":"), Err(ParseError::Syntax { .. })));
        assert!(Tree::parse("[1,2] x").is_err());
        let big = " ".repeat(MAX_JSON_BYTES + 1);
        assert!(matches!(Tree::parse(&big), Err(ParseError::TooLarge { .. })));
    }

    #[test]
    fn deep_nesting_is_rejected_not_overflowed() {
        let s = "[".repeat(100_000) + &"]".repeat(100_000);
        assert!(Tree::parse(&s).is_err());
    }

    #[test]
    fn huge_array_parses_and_flatten_caps() {
        let n = 300_000;
        let src = format!("[{}]", vec!["1"; n].join(","));
        let t = Tree::parse(&src).unwrap();
        assert_eq!(t.len(), n + 1);
        let (rows, truncated) = flatten_visible(&t, &HashSet::from([0]));
        assert_eq!(rows.len(), MAX_VISIBLE_ROWS);
        assert!(truncated);
    }

    #[test]
    fn flatten_follows_expansion_and_to_json_round_trips() {
        let t = Tree::parse(DOC).unwrap();
        assert_eq!(flatten_visible(&t, &HashSet::new()).0.len(), 1);
        let ex = t.default_expanded(10, 100);
        let (rows, trunc) = flatten_visible(&t, &ex);
        assert_eq!((rows.len(), trunc), (t.len(), false));
        assert_eq!(rows[1].depth, 1);
        let v: serde_json::Value = serde_json::from_str(&t.to_json(0, 1 << 20)).unwrap();
        assert_eq!(v, serde_json::from_str::<serde_json::Value>(DOC).unwrap());
        assert!(t.to_json(0, 10).ends_with('…'));
    }
}
