//! Browser data tables (CC0: MDN browser-compat-data + mdn-data, see
//! `data/README`). Parsed lazily from embedded TSV, zero-copy.

use std::collections::HashMap;
use std::sync::OnceLock;

const PROPS_TSV: &str = include_str!("../data/css_props.tsv");
const DOCS_TSV: &str = include_str!("../data/css_docs.tsv");
const ATRULES_TSV: &str = include_str!("../data/css_atrules.tsv");
const FUNCS_TSV: &str = include_str!("../data/css_functions.tsv");
const PSEUDOS_TSV: &str = include_str!("../data/css_pseudos.tsv");
const UNITS: &str = include_str!("../data/css_units.txt");

pub struct Prop {
    pub name: &'static str,
    /// d = deprecated, x = experimental, s = standard track.
    pub flags: &'static str,
    /// "c1 e12 f1 s1": min version per browser, `-` unsupported, `?` unknown.
    pub support: &'static str,
    pub initial: &'static str,
    pub inherited: bool,
    pub values: &'static str,
    pub syntax: &'static str,
}

pub struct Db {
    pub props: Vec<Prop>,
    by_name: HashMap<&'static str, usize>,
    docs: HashMap<&'static str, &'static str>,
    pub atrules: Vec<(&'static str, &'static str)>,
    pub functions: Vec<(&'static str, &'static str)>,
    pub pseudos: Vec<(&'static str, &'static str)>,
    pub units: Vec<&'static str>,
}

fn pairs(tsv: &'static str) -> Vec<(&'static str, &'static str)> {
    tsv.lines()
        .filter_map(|l| {
            let mut it = l.splitn(2, '\t');
            Some((it.next()?, it.next().unwrap_or("")))
        })
        .collect()
}

fn build() -> Db {
    let props: Vec<Prop> = PROPS_TSV
        .lines()
        .filter_map(|l| {
            let mut f = l.splitn(7, '\t');
            Some(Prop {
                name: f.next()?,
                flags: f.next()?,
                support: f.next()?,
                initial: f.next()?,
                inherited: f.next()? == "1",
                values: f.next()?,
                syntax: f.next().unwrap_or(""),
            })
        })
        .collect();
    let by_name = props.iter().enumerate().map(|(i, p)| (p.name, i)).collect();
    Db {
        props,
        by_name,
        docs: pairs(DOCS_TSV).into_iter().collect(),
        atrules: pairs(ATRULES_TSV),
        functions: pairs(FUNCS_TSV),
        pseudos: pairs(PSEUDOS_TSV),
        units: UNITS.lines().collect(),
    }
}

pub fn db() -> &'static Db {
    static DB: OnceLock<Db> = OnceLock::new();
    DB.get_or_init(build)
}

impl Db {
    pub fn prop(&self, name: &str) -> Option<&Prop> {
        self.by_name.get(name.to_ascii_lowercase().as_str()).map(|&i| &self.props[i])
    }

    pub fn doc(&self, name: &str) -> Option<&'static str> {
        self.docs.get(name).copied()
    }
}

/// Property names allowed even though browser data omits them.
pub fn is_known_property(name: &str) -> bool {
    name.starts_with("--")
        || db().prop(name).is_some()
        || matches!(name, "composes" | "filter" | "zoom" | "behavior" | "-ms-filter")
}

/// Human readable support line: "Chrome 1, Edge 12, Firefox 1, Safari 1".
pub fn support_line(p: &Prop) -> String {
    let names = [("c", "Chrome"), ("e", "Edge"), ("f", "Firefox"), ("s", "Safari")];
    let mut out = Vec::new();
    for tok in p.support.split(' ') {
        let (k, v) = tok.split_at(1.min(tok.len()));
        let name = names.iter().find(|(c, _)| *c == k).map(|(_, n)| *n).unwrap_or(k);
        out.push(match v {
            "-" => format!("{name}: no"),
            "?" => format!("{name}: unknown"),
            "y" => format!("{name}: yes"),
            v => format!("{name} {v}+"),
        });
    }
    out.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_tables() {
        let d = db();
        assert!(d.props.len() > 600);
        assert!(d.prop("display").unwrap().values.contains("flex"));
        assert!(d.units.contains(&"px"));
        assert!(d.atrules.iter().any(|(n, _)| *n == "@media"));
        assert!(is_known_property("--x"));
        assert!(support_line(d.prop("display").unwrap()).contains("Chrome 1+"));
    }
}
