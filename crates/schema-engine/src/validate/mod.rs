//! Schema validation over a [`Node`] tree with precise error spans.

mod array;
mod core;
mod format;
mod object;
mod scalar;
mod unevaluated;

use crate::ast::Node;
use crate::dialect::Dialect;
use crate::registry::{join, Registry};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

pub use scalar::json_eq;

pub const MAX_REF_DEPTH: usize = 48;
pub const DEFAULT_MAX_PROBLEMS: usize = 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Problem {
    pub start: usize,
    pub end: usize,
    pub message: String,
    pub severity: Severity,
    /// Schema keyword that failed (`type`, `required`, ...).
    pub code: &'static str,
}

/// A (node, schema) pair seen during validation; drives completion and hover.
#[derive(Clone)]
pub struct Match<'a> {
    pub node: usize,
    pub schema: &'a Value,
    pub base: Rc<str>,
    pub dialect: Dialect,
}

pub(crate) struct DynScope {
    pub base: Rc<str>,
    pub parent: Option<Rc<DynScope>>,
}

#[derive(Clone)]
pub(crate) struct Scope {
    pub base: Rc<str>,
    pub dialect: Dialect,
    pub dynamic: Option<Rc<DynScope>>,
    pub depth: usize,
    /// Span of the property key that owns the node, for key-anchored errors.
    pub key: Option<(usize, usize)>,
}

#[derive(Default)]
pub(crate) struct Out {
    pub problems: Vec<Problem>,
    pub props: HashSet<String>,
    pub items: usize,
    pub all_items: bool,
    pub contains: HashSet<usize>,
}

impl Out {
    pub fn ok(&self) -> bool {
        self.problems.is_empty()
    }

    pub fn merge(&mut self, o: Out) {
        self.problems.extend(o.problems);
        self.merge_eval(o.props, o.items, o.all_items, o.contains);
    }

    pub fn merge_eval(&mut self, props: HashSet<String>, items: usize, all: bool, contains: HashSet<usize>) {
        self.props.extend(props);
        self.items = self.items.max(items);
        self.all_items |= all;
        self.contains.extend(contains);
    }

    /// Problems only: a child's annotations belong to another instance location.
    pub fn merge_problems(&mut self, o: Out) {
        self.problems.extend(o.problems);
    }

    /// Annotations of a subschema that matched.
    pub fn merge_annotations(&mut self, o: Out) {
        self.merge_eval(o.props, o.items, o.all_items, o.contains);
    }
}

pub struct Validator<'a> {
    pub(crate) reg: &'a Registry,
    pub(crate) matches: Option<RefCell<Vec<Match<'a>>>>,
    pub(crate) max_problems: usize,
    pub(crate) check_formats: bool,
    regexes: RefCell<HashMap<String, Option<Rc<fancy_regex::Regex>>>>,
}

pub struct Options {
    pub collect_matches: bool,
    pub max_problems: usize,
    pub check_formats: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self { collect_matches: false, max_problems: DEFAULT_MAX_PROBLEMS, check_formats: true }
    }
}

pub struct Report<'a> {
    pub problems: Vec<Problem>,
    pub matches: Vec<Match<'a>>,
}

/// Validate `root` against the schema stored in `reg` under `schema_uri`.
pub fn validate<'a>(reg: &'a Registry, schema_uri: &str, root: &Node, opts: &Options) -> Option<Report<'a>> {
    let schema = reg.doc_for(schema_uri)?;
    Some(validate_schema(reg, schema, schema_uri, root, opts))
}

pub fn validate_schema<'a>(reg: &'a Registry, schema: &'a Value, base: &str, root: &Node, opts: &Options) -> Report<'a> {
    let v = Validator {
        reg,
        matches: opts.collect_matches.then(|| RefCell::new(Vec::new())),
        max_problems: opts.max_problems,
        check_formats: opts.check_formats,
        regexes: RefCell::new(HashMap::new()),
    };
    let base: Rc<str> = Rc::from(base);
    let sc = Scope {
        dialect: Dialect::of_schema(schema).unwrap_or(Dialect::Draft2020),
        dynamic: Some(Rc::new(DynScope { base: base.clone(), parent: None })),
        base,
        depth: 0,
        key: None,
    };
    let out = v.validate(root, schema, &sc);
    let mut problems = out.problems;
    problems.truncate(opts.max_problems);
    Report { problems, matches: v.matches.map(RefCell::into_inner).unwrap_or_default() }
}

impl<'a> Validator<'a> {
    pub(crate) fn problem(&self, start: usize, end: usize, code: &'static str, message: String) -> Problem {
        Problem { start, end, message, severity: Severity::Error, code }
    }

    pub(crate) fn at_node(&self, n: &Node, code: &'static str, message: String) -> Problem {
        self.problem(n.start, n.end, code, message)
    }

    /// Compiled pattern, cached; `None` when the pattern is invalid.
    pub(crate) fn regex(&self, pattern: &str) -> Option<Rc<fancy_regex::Regex>> {
        let mut cache = self.regexes.borrow_mut();
        if let Some(r) = cache.get(pattern) {
            return r.clone();
        }
        let re = fancy_regex::Regex::new(pattern).ok().map(Rc::new);
        if cache.len() < 512 {
            cache.insert(pattern.to_string(), re.clone());
        }
        re
    }

    pub(crate) fn need_all(&self) -> bool {
        self.matches.is_some() || self.reg.uses_unevaluated
    }

    pub(crate) fn validate(&self, node: &Node, schema: &'a Value, sc: &Scope) -> Out {
        match schema {
            Value::Bool(true) => Out::default(),
            Value::Bool(false) => {
                let mut o = Out::default();
                o.problems.push(self.at_node(node, "not", "Matches a schema that is not allowed.".into()));
                o
            }
            Value::Object(_) => self.validate_object_schema(node, schema, sc),
            _ => Out::default(),
        }
    }

    fn validate_object_schema(&self, node: &Node, schema: &'a Value, sc: &Scope) -> Out {
        let mut sc = sc.clone();
        let ignore_id = sc.dialect.ref_overrides_siblings() && schema.get("$ref").is_some();
        if let Some(id) = schema.get(sc.dialect.id_keyword()).and_then(Value::as_str).filter(|_| !ignore_id) {
            if !id.starts_with('#') {
                let abs = join(&sc.base, id);
                sc.base = Rc::from(crate::registry::split_fragment(&abs).0);
                sc.dynamic = Some(Rc::new(DynScope { base: sc.base.clone(), parent: sc.dynamic.clone() }));
                if let Some(d) = Dialect::of_schema(schema) {
                    sc.dialect = d;
                }
            }
        }
        if let Some(m) = &self.matches {
            m.borrow_mut().push(Match { node: node as *const Node as usize, schema, base: sc.base.clone(), dialect: sc.dialect });
        }
        let mut out = Out::default();
        if let Some(r) = schema.get("$ref").and_then(Value::as_str) {
            self.apply_ref(node, r, &sc, &mut out, false);
            if sc.dialect.ref_overrides_siblings() {
                return out;
            }
        }
        scalar::check(self, node, schema, &sc, &mut out);
        match &node.kind {
            crate::ast::Kind::Object(_) => object::check(self, node, schema, &sc, &mut out),
            crate::ast::Kind::Array(_) => array::check(self, node, schema, &sc, &mut out),
            _ => {}
        }
        core::check(self, node, schema, &sc, &mut out);
        if self.reg.uses_unevaluated {
            unevaluated::check(self, node, schema, &sc, &mut out);
        }
        if let Some(msg) = schema.get("deprecationMessage").and_then(Value::as_str) {
            if let Some(key) = sc.key {
                out.problems.push(Problem { start: key.0, end: key.1, message: msg.to_string(), severity: Severity::Warning, code: "deprecated" });
            }
        }
        out.problems.truncate(self.max_problems);
        out
    }
}
