//! Emmet abbreviation parser: text -> item tree.
use super::snippets;

pub const MAX_ABBR: usize = 2000;
pub const MAX_REPEAT: usize = 500;
pub const MAX_DEPTH: usize = 64;

/// Attribute; `value == None` is a boolean attribute.
#[derive(Clone, Debug)]
pub struct Attr {
    pub name: String,
    pub value: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Elem {
    pub name: Option<String>,
    pub attrs: Vec<Attr>,
    pub text: Option<String>,
}

#[derive(Clone, Debug)]
pub enum Kind {
    Elem(Elem),
    Group,
}

#[derive(Clone, Debug)]
pub struct Item {
    pub kind: Kind,
    pub mult: Option<usize>,
    pub children: Vec<Item>,
}

/// Add or replace an attribute; `class` values are merged.
pub fn push_attr(attrs: &mut Vec<Attr>, name: &str, value: Option<String>) {
    if let Some(a) = attrs.iter_mut().find(|a| a.name == name) {
        if name == "class" {
            if let (Some(old), Some(new)) = (a.value.clone(), value.clone()) {
                a.value = Some(if old.is_empty() {
                    new
                } else if new.is_empty() {
                    old
                } else {
                    format!("{old} {new}")
                });
                return;
            }
        }
        a.value = value;
    } else {
        attrs.push(Attr { name: name.to_string(), value });
    }
}

pub fn parse(abbr: &str) -> Result<Vec<Item>, String> {
    if abbr.chars().count() > MAX_ABBR {
        return Err(format!("abbreviation longer than {MAX_ABBR} characters"));
    }
    let mut p = Parser { s: abbr.chars().collect(), pos: 0, resolve: true };
    let (items, _) = p.list(0, true)?;
    if let Some(c) = p.peek() {
        return p.err(&format!("unexpected '{c}'"));
    }
    Ok(items)
}

pub(crate) struct Parser {
    pub(crate) s: Vec<char>,
    pub(crate) pos: usize,
    /// Resolve snippets (false while parsing snippet bodies).
    pub(crate) resolve: bool,
}

impl Parser {
    pub(crate) fn peek(&self) -> Option<char> {
        self.s.get(self.pos).copied()
    }

    pub(crate) fn err<T>(&self, msg: &str) -> Result<T, String> {
        Err(format!("{msg} at position {}", self.pos))
    }

    fn at_list_end(&self) -> bool {
        matches!(self.peek(), None | Some(')'))
    }

    /// Parse siblings; returns the items and the number of `^` that ended the list.
    fn list(&mut self, nest: usize, root: bool) -> Result<(Vec<Item>, usize), String> {
        if nest > MAX_DEPTH {
            return self.err("nesting too deep");
        }
        let mut items: Vec<Item> = Vec::new();
        loop {
            if !items.is_empty() && self.at_list_end() {
                return Ok((items, 0));
            }
            let mut unit = self.unit(nest)?;
            match self.peek() {
                Some('>') => {
                    self.pos += 1;
                    let (kids, up) = self.list(nest + 1, false)?;
                    match unit.last_mut() {
                        Some(Item { kind: Kind::Elem(_), children, .. }) => children.extend(kids),
                        _ => return self.err("a group cannot have children"),
                    }
                    items.extend(unit);
                    if up == 0 {
                        return Ok((items, 0));
                    }
                    if up > 1 && !root {
                        return Ok((items, up - 1));
                    }
                }
                Some('+') => {
                    self.pos += 1;
                    items.extend(unit);
                }
                Some('^') => {
                    let mut k = 0;
                    while self.peek() == Some('^') {
                        k += 1;
                        self.pos += 1;
                    }
                    items.extend(unit);
                    if !root {
                        return Ok((items, k));
                    }
                }
                _ => {
                    items.extend(unit);
                    return Ok((items, 0));
                }
            }
        }
    }

    fn unit(&mut self, nest: usize) -> Result<Vec<Item>, String> {
        if self.peek() == Some('(') {
            self.pos += 1;
            let (kids, _) = self.list(nest + 1, true)?;
            if self.peek() != Some(')') {
                return self.err("missing ')'");
            }
            self.pos += 1;
            let mult = if self.peek() == Some('*') {
                self.pos += 1;
                Some(self.number()?)
            } else {
                None
            };
            return Ok(vec![Item { kind: Kind::Group, mult, children: kids }]);
        }
        self.element()
    }

    fn element(&mut self) -> Result<Vec<Item>, String> {
        let start = self.pos;
        let mut e = Elem::default();
        let mut mult = None;
        let mut name = self.name();
        if self.resolve && !name.is_empty() && self.peek() == Some('+') {
            let key = format!("{name}+");
            let next = self.s.get(self.pos + 1).copied();
            if snippets::lookup(&key).is_some() && matches!(next, None | Some(')' | '^' | '>' | '*')) {
                self.pos += 1;
                name = key;
            }
        }
        loop {
            match self.peek() {
                Some('#') => {
                    self.pos += 1;
                    let id = self.ident()?;
                    push_attr(&mut e.attrs, "id", Some(id));
                }
                Some('.') => {
                    self.pos += 1;
                    let c = self.ident()?;
                    push_attr(&mut e.attrs, "class", Some(c));
                }
                Some('[') => {
                    self.pos += 1;
                    self.attrs(&mut e.attrs)?;
                }
                Some('{') => {
                    self.pos += 1;
                    e.text = Some(self.text()?);
                }
                Some('*') => {
                    self.pos += 1;
                    mult = Some(self.number()?);
                }
                _ => break,
            }
        }
        if self.pos == start {
            return match self.peek() {
                Some(c) => self.err(&format!("unexpected '{c}'")),
                None => self.err("expected an element"),
            };
        }
        if !name.is_empty() {
            e.name = Some(name.clone());
            if self.resolve {
                if let Some(n) = snippets::lorem_count(&name) {
                    e.name = None;
                    e.text = Some(snippets::lorem(n));
                } else if let Some(repl) = snippets::lookup(&name) {
                    return apply_snippet(repl, e, mult);
                }
            }
        }
        Ok(vec![Item { kind: Kind::Elem(e), mult, children: Vec::new() }])
    }
}

/// Merge the user's decorations into a parsed snippet body.
fn apply_snippet(repl: &str, user: Elem, mult: Option<usize>) -> Result<Vec<Item>, String> {
    let mut sub = Parser { s: repl.chars().collect(), pos: 0, resolve: false };
    let (mut items, _) = sub.list(0, true)?;
    if items.len() == 1 {
        let top = &mut items[0];
        if let Kind::Elem(se) = &mut top.kind {
            for a in user.attrs {
                push_attr(&mut se.attrs, &a.name, a.value);
            }
            if user.text.is_some() {
                se.text = user.text;
            }
        }
        if mult.is_some() {
            top.mult = mult;
        }
    }
    Ok(items)
}
