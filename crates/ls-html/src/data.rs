//! HTML data tables (CC0 BCD for names/support, original text for docs).
//! See `data/README` in ls-css for provenance.

use std::collections::HashMap;
use std::sync::OnceLock;

const ELEMENTS: &str = include_str!("../data/html_elements.tsv");
const GLOBALS: &str = include_str!("../data/html_global_attrs.tsv");
const ATTR_SUPPORT: &str = include_str!("../data/html_attr_support.tsv");
const DOCS: &str = include_str!("../data/html_docs.tsv");
const VALUES: &str = include_str!("../data/html_values.tsv");

pub const EVENTS: &[&str] = &[
    "onabort", "onblur", "onchange", "onclick", "oncontextmenu", "ondblclick", "ondrag", "ondrop", "onerror",
    "onfocus", "oninput", "oninvalid", "onkeydown", "onkeypress", "onkeyup", "onload", "onmousedown",
    "onmouseenter", "onmouseleave", "onmousemove", "onmouseout", "onmouseover", "onmouseup", "onreset",
    "onresize", "onscroll", "onselect", "onsubmit", "ontoggle", "onwheel",
];

const BOOLEAN: &[&str] = &[
    "allowfullscreen", "async", "autofocus", "autoplay", "checked", "controls", "default", "defer", "disabled",
    "formnovalidate", "hidden", "inert", "ismap", "itemscope", "loop", "multiple", "muted", "nomodule",
    "novalidate", "open", "playsinline", "readonly", "required", "reversed", "selected",
];

pub struct ElementData {
    pub name: &'static str,
    pub flags: &'static str,
    pub support: &'static str,
    pub attrs: Vec<&'static str>,
}

pub struct Db {
    pub elements: Vec<ElementData>,
    by_name: HashMap<&'static str, usize>,
    pub globals: Vec<(&'static str, &'static str)>,
    attr_support: HashMap<&'static str, &'static str>,
    docs: HashMap<&'static str, &'static str>,
    values: HashMap<&'static str, Vec<&'static str>>,
}

fn build() -> Db {
    let elements: Vec<ElementData> = ELEMENTS
        .lines()
        .filter_map(|l| {
            let mut f = l.splitn(4, '\t');
            Some(ElementData {
                name: f.next()?,
                flags: f.next()?,
                support: f.next()?,
                attrs: f.next().unwrap_or("").split(' ').filter(|a| !a.is_empty()).collect(),
            })
        })
        .collect();
    let by_name = elements.iter().enumerate().map(|(i, e)| (e.name, i)).collect();
    let globals = GLOBALS
        .lines()
        .filter_map(|l| {
            let mut f = l.splitn(3, '\t');
            Some((f.next()?, f.next()?))
        })
        .collect();
    let attr_support = ATTR_SUPPORT
        .lines()
        .filter_map(|l| {
            let mut f = l.splitn(3, '\t');
            let k = f.next()?;
            f.next()?;
            Some((k, f.next()?))
        })
        .collect();
    let docs = DOCS.lines().filter_map(|l| l.split_once('\t')).collect();
    let values = VALUES
        .lines()
        .map(|l| {
            let (k, v) = l.split_once('\t').unwrap_or((l, ""));
            (k, v.split(' ').filter(|x| !x.is_empty()).collect())
        })
        .collect();
    Db { elements, by_name, globals, attr_support, docs, values }
}

pub fn db() -> &'static Db {
    static DB: OnceLock<Db> = OnceLock::new();
    DB.get_or_init(build)
}

impl Db {
    pub fn element(&self, name: &str) -> Option<&ElementData> {
        self.by_name.get(name).map(|&i| &self.elements[i])
    }

    pub fn element_doc(&self, name: &str) -> Option<&'static str> {
        self.docs.get(name).copied()
    }

    pub fn attr_doc(&self, el: &str, attr: &str) -> Option<&'static str> {
        self.docs.get(format!("{el}.{attr}").as_str()).or_else(|| self.docs.get(format!("*.{attr}").as_str())).copied()
    }

    pub fn attr_values(&self, el: &str, attr: &str) -> &[&'static str] {
        let k = format!("{el}.{attr}");
        self.values.get(k.as_str()).or_else(|| self.values.get(format!("*.{attr}").as_str())).map_or(&[], |v| v.as_slice())
    }

    pub fn attr_support(&self, el: &str, attr: &str) -> Option<&'static str> {
        let k = format!("{el}.{attr}");
        self.attr_support.get(k.as_str()).copied().or_else(|| {
            self.globals.iter().find(|(n, _)| *n == attr).map(|(_, s)| *s)
        })
    }

    pub fn is_known_attr(&self, el: &str, attr: &str) -> bool {
        attr.starts_with("data-") || attr.starts_with("aria-") || EVENTS.contains(&attr)
            || self.globals.iter().any(|(n, _)| *n == attr)
            || self.element(el).is_some_and(|e| e.attrs.contains(&attr))
    }
}

pub fn is_boolean(attr: &str) -> bool {
    BOOLEAN.contains(&attr)
}

/// "c1 e12 f1 s1" -> "Chrome 1+, Edge 12+, Firefox 1+, Safari 1+".
pub fn support_line(s: &str) -> String {
    let names = [("c", "Chrome"), ("e", "Edge"), ("f", "Firefox"), ("s", "Safari")];
    s.split(' ')
        .filter(|t| !t.is_empty())
        .map(|tok| {
            let (k, v) = tok.split_at(1);
            let n = names.iter().find(|(c, _)| *c == k).map_or(k, |(_, n)| n);
            match v {
                "-" => format!("{n}: no"),
                "?" => format!("{n}: unknown"),
                "y" => format!("{n}: yes"),
                v => format!("{n} {v}+"),
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_load() {
        let d = db();
        assert!(d.elements.len() > 100);
        assert!(d.element("a").unwrap().attrs.contains(&"href"));
        assert!(d.attr_doc("a", "href").is_some() && d.attr_doc("div", "id").is_some());
        assert!(d.attr_values("input", "type").contains(&"checkbox"));
        assert!(d.is_known_attr("div", "class") && !d.is_known_attr("div", "bogus"));
        assert!(support_line("c1 e12 f1 s1").starts_with("Chrome 1+"));
    }
}
