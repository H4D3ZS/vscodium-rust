//! Color parsing (hex, rgb, hsl, hwb, named), document colors, presentations.

use crate::doc::Doc;
use crate::named_colors;
use crate::scan::Kind;
use crate::text::is_ident_byte;
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}

const NO_NAMED: &[&str] = &[
    "font-family", "font", "animation-name", "animation", "grid-area", "grid-template-areas",
    "content", "will-change", "transition-property", "transition", "view-transition-name",
    "list-style", "quotes", "counter-reset", "counter-increment", "src",
];

fn rgb8(v: u32, a: f64) -> Rgba {
    Rgba { r: ((v >> 16) & 255) as f64 / 255.0, g: ((v >> 8) & 255) as f64 / 255.0, b: (v & 255) as f64 / 255.0, a }
}

fn hex(s: &str) -> Option<Rgba> {
    if !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let h = |i: usize, n: usize| u32::from_str_radix(&s[i..i + n], 16).ok();
    match s.len() {
        3 | 4 => {
            let c = |i: usize| h(i, 1).map(|v| (v * 17) as f64 / 255.0);
            let a = if s.len() == 4 { c(3)? } else { 1.0 };
            Some(Rgba { r: c(0)?, g: c(1)?, b: c(2)?, a })
        }
        6 | 8 => {
            let a = if s.len() == 8 { h(6, 2)? as f64 / 255.0 } else { 1.0 };
            Some(rgb8(h(0, 6)?, a))
        }
        _ => None,
    }
}

fn hsl_to_rgb(h: f64, s: f64, l: f64, a: f64) -> Rgba {
    let h = h.rem_euclid(360.0) / 360.0;
    let t2 = if l <= 0.5 { l * (s + 1.0) } else { l + s - l * s };
    let t1 = l * 2.0 - t2;
    let f = |mut t: f64| {
        t = t.rem_euclid(1.0);
        if t * 6.0 < 1.0 {
            t1 + (t2 - t1) * t * 6.0
        } else if t * 2.0 < 1.0 {
            t2
        } else if t * 3.0 < 2.0 {
            t1 + (t2 - t1) * (2.0 / 3.0 - t) * 6.0
        } else {
            t1
        }
    };
    Rgba { r: f(h + 1.0 / 3.0), g: f(h), b: f(h - 1.0 / 3.0), a }
}

fn nums(args: &str) -> Option<Vec<(f64, bool)>> {
    let mut out = Vec::new();
    for t in args.split(|c: char| c == ',' || c == '/' || c.is_whitespace()).filter(|t| !t.is_empty()) {
        let (num, pct) = match t.strip_suffix('%') {
            Some(n) => (n, true),
            None => (t.trim_end_matches(|c: char| c.is_ascii_alphabetic()), false),
        };
        out.push((num.parse::<f64>().ok()?, pct));
    }
    Some(out)
}

fn function_color(name: &str, args: &str) -> Option<Rgba> {
    let v = nums(args)?;
    if v.len() < 3 || v.len() > 4 {
        return None;
    }
    let alpha = v.get(3).map_or(1.0, |&(a, p)| if p { a / 100.0 } else { a }).clamp(0.0, 1.0);
    match name {
        "rgb" | "rgba" => {
            let c = |(n, p): (f64, bool)| (if p { n / 100.0 } else { n / 255.0 }).clamp(0.0, 1.0);
            Some(Rgba { r: c(v[0]), g: c(v[1]), b: c(v[2]), a: alpha })
        }
        "hsl" | "hsla" => Some(hsl_to_rgb(v[0].0, v[1].0 / 100.0, v[2].0 / 100.0, alpha)),
        "hwb" => {
            let (w, b) = (v[1].0 / 100.0, v[2].0 / 100.0);
            let (w, b) = if w + b > 1.0 { (w / (w + b), b / (w + b)) } else { (w, b) };
            let base = hsl_to_rgb(v[0].0, 1.0, 0.5, alpha);
            let m = |x: f64| x * (1.0 - w - b) + w;
            Some(Rgba { r: m(base.r), g: m(base.g), b: m(base.b), a: alpha })
        }
        _ => None,
    }
}

/// Try to read a color starting at byte `i` of `s`. Returns (end, color).
pub fn parse_at(s: &str, i: usize, allow_named: bool) -> Option<(usize, Rgba)> {
    let b = s.as_bytes();
    if b[i] == b'#' {
        let mut e = i + 1;
        while e < b.len() && b[e].is_ascii_alphanumeric() {
            e += 1;
        }
        return hex(&s[i + 1..e]).map(|c| (e, c));
    }
    if !b[i].is_ascii_alphabetic() || (i > 0 && (is_ident_byte(b[i - 1]) || matches!(b[i - 1], b'$' | b'@' | b'.' | b'#'))) {
        return None;
    }
    let mut e = i;
    while e < b.len() && is_ident_byte(b[e]) {
        e += 1;
    }
    let word = &s[i..e];
    if b.get(e) == Some(&b'(') {
        let close = s[e..].find(')')? + e;
        return function_color(&word.to_ascii_lowercase(), &s[e + 1..close]).map(|c| (close + 1, c));
    }
    if allow_named {
        return named_colors::lookup(word).map(|v| (e, rgb8(v, 1.0)));
    }
    None
}

pub fn document_colors(doc: &Doc) -> Vec<Value> {
    let mut out = Vec::new();
    doc.sheet.walk(&mut |n, _| {
        if !matches!(n.kind, Kind::Decl | Kind::Var) || out.len() >= 5000 {
            return;
        }
        let prop = doc.str(n.head).to_ascii_lowercase();
        let named = !NO_NAMED.contains(&prop.as_str());
        let (vs, ve) = n.value;
        let v = &doc.text[vs..ve];
        let mut i = 0;
        while i < v.len() {
            if !v.is_char_boundary(i) {
                i += 1;
                continue;
            }
            if let Some(skip) = skip_opaque(v, i) {
                i = skip;
            } else if let Some((e, c)) = parse_at(v, i, named) {
                out.push(json!({"range": doc.range(vs + i, vs + e), "color": color_json(c)}));
                i = e;
            } else {
                i += 1;
            }
        }
    });
    out
}

fn skip_opaque(v: &str, i: usize) -> Option<usize> {
    let b = v.as_bytes();
    if matches!(b[i], b'"' | b'\'') {
        return Some(v[i + 1..].find(b[i] as char).map_or(v.len(), |p| i + 2 + p));
    }
    if v[i..].len() > 4 && v[i..i + 4].eq_ignore_ascii_case("url(") {
        return Some(v[i..].find(')').map_or(v.len(), |p| i + p + 1));
    }
    None
}

fn color_json(c: Rgba) -> Value {
    json!({"red": c.r, "green": c.g, "blue": c.b, "alpha": c.a})
}

fn from_json(v: &Value) -> Rgba {
    let f = |k: &str| v[k].as_f64().unwrap_or(0.0);
    Rgba { r: f("red"), g: f("green"), b: f("blue"), a: f("alpha") }
}

pub fn presentations(color: &Value, range: &Value) -> Vec<Value> {
    let c = from_json(color);
    let q = |x: f64| (x * 255.0).round() as u32;
    let (r, g, b) = (q(c.r), q(c.g), q(c.b));
    let alpha = (c.a * 100.0).round() / 100.0;
    let rgb = if c.a < 1.0 { format!("rgba({r}, {g}, {b}, {alpha})") } else { format!("rgb({r}, {g}, {b})") };
    let hexs = if c.a < 1.0 { format!("#{r:02x}{g:02x}{b:02x}{:02x}", q(c.a)) } else { format!("#{r:02x}{g:02x}{b:02x}") };
    let (h, s, l) = to_hsl(c);
    let hsl = if c.a < 1.0 { format!("hsla({h}, {s}%, {l}%, {alpha})") } else { format!("hsl({h}, {s}%, {l}%)") };
    [rgb, hexs, hsl]
        .into_iter()
        .map(|l| json!({"label": l, "textEdit": {"range": range, "newText": l}}))
        .collect()
}

fn to_hsl(c: Rgba) -> (u32, u32, u32) {
    let (max, min) = (c.r.max(c.g).max(c.b), c.r.min(c.g).min(c.b));
    let l = (max + min) / 2.0;
    let d = max - min;
    let (mut h, mut s) = (0.0, 0.0);
    if d > 0.0 {
        s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
        let sector = if max == c.r {
            (c.g - c.b) / d + if c.g < c.b { 6.0 } else { 0.0 }
        } else if max == c.g {
            (c.b - c.r) / d + 2.0
        } else {
            (c.r - c.g) / d + 4.0
        };
        h = sector * 60.0;
    }
    (h.round() as u32 % 360, (s * 100.0).round() as u32, (l * 100.0).round() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_forms() {
        assert_eq!(parse_at("#f00", 0, true).unwrap().1.r, 1.0);
        let (_, c) = parse_at("rgb(0, 128, 255 / 50%)", 0, true).unwrap();
        assert!((c.g - 128.0 / 255.0).abs() < 1e-9 && c.a == 0.5);
        let (_, c) = parse_at("hsl(120, 100%, 50%)", 0, true).unwrap();
        assert!((c.g - 1.0).abs() < 1e-9 && c.r.abs() < 1e-9);
        assert!(parse_at("redish", 0, true).is_none());
        assert!(parse_at("#12", 0, true).is_none());
    }
}
