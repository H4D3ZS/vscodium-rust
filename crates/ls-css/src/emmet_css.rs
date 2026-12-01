//! CSS Emmet (pure std): `m10-20` -> `margin: 10px 20px;`.
//!
//! Rules: integers get `px`, floats `em` (`line-height` floats stay unitless,
//! unitless properties such as `z-index`/`opacity` never get a unit, `0` has no
//! unit). Unit aliases: `p` -> `%`, `e` -> `em`, `x` -> `ex`. `-` separates
//! values (`m10--5` -> `10px -5px`). With no value a stop `${1}` is emitted
//! (or nothing when `snippet_stops` is false). Properties are resolved from the
//! abbreviation table, a canonical name, or a unique fuzzy (subsequence) match.

mod data;

use data::{COMMON, KEYWORDS, PROPS, SPECIAL, UNITLESS};

/// Expand a CSS abbreviation (`+` separates declarations); `None` if unknown.
pub fn expand_css(abbr: &str, snippet_stops: bool) -> Option<String> {
    let abbr = abbr.trim();
    if abbr.is_empty() || abbr.len() > 500 {
        return None;
    }
    let mut lines = Vec::new();
    let mut base = 0;
    for part in abbr.split('+') {
        let tpl = declaration(part)?;
        let (line, used) = finish(&tpl, snippet_stops, base);
        base += used;
        lines.push(line);
    }
    Some(lines.join("\n"))
}

/// Find the trailing CSS abbreviation of the text before the cursor.
pub fn extract_css_abbreviation(line: &str) -> Option<(usize, &str)> {
    let start = line
        .char_indices()
        .rev()
        .take_while(|(_, c)| c.is_alphanumeric() || "-#.%:!+$@".contains(*c))
        .last()
        .map(|(i, _)| i)?;
    let s = &line[start..];
    let first = s.chars().next()?;
    (first.is_alphabetic() || first == '-').then_some((start, s))
}

/// Build the declaration template for one abbreviation (`prop: value;`).
fn declaration(part: &str) -> Option<String> {
    let (body, imp) = match part.strip_suffix('!') {
        Some(b) => (b, " !important"),
        None => (part, ""),
    };
    if body.is_empty() {
        return None;
    }
    if let Some((_, tpl)) = SPECIAL.iter().find(|(k, _)| *k == body) {
        return Some(format!("{tpl}{imp};"));
    }
    if let Some((l, r)) = body.split_once(':') {
        let (prop, known) = match resolve(l) {
            Some(p) => (p, true),
            None if is_ident(l) => (l.to_string(), false),
            None => return None,
        };
        let value = if r.is_empty() {
            "${1}".to_string()
        } else if !known {
            r.to_string()
        } else {
            colon_value(&prop, r)
        };
        return Some(format!("{prop}: {value}{imp};"));
    }
    let idx = body.find(|c: char| c.is_ascii_digit() || ".#-".contains(c));
    let (abbr, rest) = match idx {
        Some(0) => return None,
        Some(i) => (&body[..i], &body[i..]),
        None => (body, ""),
    };
    let prop = resolve(abbr)?;
    let value = if rest.is_empty() { "${1}".to_string() } else { tokens(&prop, rest) };
    Some(format!("{prop}: {value}{imp};"))
}

fn is_ident(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_lowercase())
        && s.chars().all(|c| c.is_ascii_lowercase() || c == '-')
}

/// Property for an abbreviation: table, canonical name, then unique fuzzy match.
fn resolve(abbr: &str) -> Option<String> {
    if let Some((_, p)) = PROPS.iter().find(|(k, _)| *k == abbr) {
        return Some(p.to_string());
    }
    if PROPS.iter().any(|(_, p)| *p == abbr) {
        return Some(abbr.to_string());
    }
    if abbr.len() < 2 || !abbr.is_ascii() {
        return None;
    }
    let mut found: Option<&str> = None;
    for (_, p) in PROPS {
        if p.starts_with(&abbr[..1]) && is_subsequence(abbr, p) && found != Some(p) {
            if found.is_some() {
                return None;
            }
            found = Some(p);
        }
    }
    found.map(str::to_string)
}

fn is_subsequence(needle: &str, hay: &str) -> bool {
    let mut it = hay.chars();
    needle.chars().all(|c| it.any(|h| h == c))
}

fn keyword(prop: &str, t: &str) -> Option<&'static str> {
    let group = KEYWORDS.iter().find(|(ps, _)| ps.split(',').any(|p| p == prop));
    group
        .and_then(|(_, kw)| kw.iter().find(|(k, _)| *k == t))
        .or_else(|| COMMON.iter().find(|(k, _)| *k == t))
        .map(|(_, v)| *v)
}

/// Value after `prop:` - keyword alias, numeric shorthand, or raw text.
fn colon_value(prop: &str, r: &str) -> String {
    if let Some(k) = keyword(prop, r) {
        return k.to_string();
    }
    if r.starts_with(|c: char| c.is_ascii_digit() || ".#-".contains(c)) {
        return tokens(prop, r);
    }
    r.to_string()
}

/// Split `10-20--5` style value lists and convert each token.
fn tokens(prop: &str, s: &str) -> String {
    let (mut out, mut cur) = (Vec::new(), String::new());
    for c in s.chars() {
        if c != '-' {
            cur.push(c);
        } else if cur.is_empty() {
            cur.push('-');
        } else {
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out.iter().map(|t| token(prop, t)).collect::<Vec<_>>().join(" ")
}

fn token(prop: &str, t: &str) -> String {
    if let Some(h) = t.strip_prefix('#') {
        return hex(h).unwrap_or_else(|| t.to_string());
    }
    if let Some(n) = number(prop, t) {
        return n;
    }
    keyword(prop, t).unwrap_or(t).to_string()
}

fn hex(h: &str) -> Option<String> {
    if h.is_empty() || !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    Some(match h.len() {
        1 | 2 => format!("#{}", h.repeat(3)),
        _ => format!("#{h}"),
    })
}

fn number(prop: &str, t: &str) -> Option<String> {
    let (sign, rest) = match t.strip_prefix('-') {
        Some(r) => ("-", r),
        None => ("", t),
    };
    let nd = rest.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(rest.len());
    let (num, unit) = rest.split_at(nd);
    if !num.chars().any(|c| c.is_ascii_digit()) || num.matches('.').count() > 1 {
        return None;
    }
    if !unit.chars().all(|c| c.is_ascii_lowercase() || c == '%') {
        return None;
    }
    let float = num.contains('.');
    let mut n = num.trim_end_matches('.').to_string();
    if n.starts_with('.') {
        n.insert(0, '0');
    }
    let unit = match unit {
        "" if UNITLESS.contains(&prop) => "",
        "" if prop == "line-height" => if float { "" } else { "px" },
        "" if n.chars().all(|c| c == '0' || c == '.') => "",
        "" => if float { "em" } else { "px" },
        "p" => "%",
        "e" => "em",
        "x" => "ex",
        u => u,
    };
    Some(format!("{sign}{n}{unit}"))
}

/// Renumber `${n}` stops starting after `base`; returns the line and stops used.
fn finish(tpl: &str, stops: bool, base: usize) -> (String, usize) {
    let (mut out, mut used) = (String::new(), 0);
    let mut rest = tpl;
    while let Some(i) = rest.find("${") {
        out.push_str(&rest[..i]);
        let after = &rest[i + 2..];
        let Some(end) = after.find('}') else { break };
        let inner = &after[..end];
        let (num, def) = inner.split_once(':').unwrap_or((inner, ""));
        let n: usize = num.parse().unwrap_or(1);
        used = used.max(n);
        if stops {
            let id = base + n;
            if def.is_empty() {
                out.push_str(&format!("${{{id}}}"));
            } else {
                out.push_str(&format!("${{{id}:{def}}}"));
            }
        } else {
            out.push_str(def);
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    (out, used)
}
