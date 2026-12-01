//! Position-carrying document tree shared by the JSON and YAML front ends.
//! All offsets are byte offsets into the original source text.

use serde_json::{Map, Number, Value};

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Null,
    Bool(bool),
    Number(Number),
    String(String),
    Array(Vec<Node>),
    Object(Vec<Prop>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub kind: Kind,
    pub start: usize,
    pub end: usize,
}

/// One `key: value` entry. `value` is `None` for a key whose value is missing.
#[derive(Debug, Clone, PartialEq)]
pub struct Prop {
    pub key: String,
    pub key_start: usize,
    pub key_end: usize,
    pub value: Option<Node>,
}

/// A step in a path from the root to a node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Seg {
    Key(String),
    Index(usize),
}

impl Node {
    pub fn new(kind: Kind, start: usize, end: usize) -> Self {
        Self { kind, start, end }
    }

    pub fn type_name(&self) -> &'static str {
        match &self.kind {
            Kind::Null => "null",
            Kind::Bool(_) => "boolean",
            Kind::Number(_) => "number",
            Kind::String(_) => "string",
            Kind::Array(_) => "array",
            Kind::Object(_) => "object",
        }
    }

    pub fn get(&self, key: &str) -> Option<&Node> {
        match &self.kind {
            Kind::Object(props) => props.iter().find(|p| p.key == key).and_then(|p| p.value.as_ref()),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match &self.kind {
            Kind::String(s) => Some(s),
            _ => None,
        }
    }

    /// Plain JSON value (positions dropped). Missing values become `null`.
    pub fn to_value(&self) -> Value {
        match &self.kind {
            Kind::Null => Value::Null,
            Kind::Bool(b) => Value::Bool(*b),
            Kind::Number(n) => Value::Number(n.clone()),
            Kind::String(s) => Value::String(s.clone()),
            Kind::Array(items) => Value::Array(items.iter().map(Node::to_value).collect()),
            Kind::Object(props) => {
                let mut m = Map::new();
                for p in props {
                    let v = p.value.as_ref().map_or(Value::Null, Node::to_value);
                    m.insert(p.key.clone(), v);
                }
                Value::Object(m)
            }
        }
    }

    /// Direct children as nodes (array items or property values).
    pub fn children(&self) -> Vec<&Node> {
        match &self.kind {
            Kind::Array(items) => items.iter().collect(),
            Kind::Object(props) => props.iter().filter_map(|p| p.value.as_ref()).collect(),
            _ => Vec::new(),
        }
    }

    pub fn contains(&self, offset: usize) -> bool {
        offset >= self.start && offset <= self.end
    }

    /// Deepest node containing `offset` plus its path. Values win over keys; when
    /// `offset` is inside a property key, the returned `Prop` is that property.
    pub fn locate(&self, offset: usize) -> Located<'_> {
        let mut loc = Located { node: self, path: Vec::new(), key_of: None };
        let mut cur = self;
        loop {
            let next = match &cur.kind {
                Kind::Object(props) => props.iter().find_map(|p| {
                    if offset >= p.key_start && offset <= p.key_end {
                        loc.key_of = Some(p);
                        loc.path.push(Seg::Key(p.key.clone()));
                        return None;
                    }
                    p.value.as_ref().filter(|v| v.contains(offset) && offset > p.key_end).map(|v| (Seg::Key(p.key.clone()), v))
                }),
                Kind::Array(items) => items
                    .iter()
                    .enumerate()
                    .find(|(_, v)| v.contains(offset))
                    .map(|(i, v)| (Seg::Index(i), v)),
                _ => None,
            };
            match next {
                Some((seg, n)) => {
                    loc.path.push(seg);
                    loc.node = n;
                    cur = n;
                }
                None => return loc,
            }
        }
    }
}

#[derive(Debug)]
pub struct Located<'a> {
    pub node: &'a Node,
    pub path: Vec<Seg>,
    pub key_of: Option<&'a Prop>,
}

/// Keys that appear more than once in the same object, as `(start, end, key)`
/// of every repeated occurrence. Stops after `limit` hits.
pub fn duplicate_keys(n: &Node, limit: usize, out: &mut Vec<(usize, usize, String)>) {
    if out.len() >= limit {
        return;
    }
    if let Kind::Object(props) = &n.kind {
        let mut seen = std::collections::HashSet::new();
        for p in props {
            if !seen.insert(p.key.as_str()) {
                out.push((p.key_start, p.key_end, p.key.clone()));
            }
        }
    }
    for c in n.children() {
        duplicate_keys(c, limit, out);
    }
}

/// Total node count, used to bound work on adversarial inputs.
pub fn count_nodes(n: &Node) -> usize {
    1 + n.children().into_iter().map(count_nodes).sum::<usize>()
}
