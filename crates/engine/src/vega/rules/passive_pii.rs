//! PII detectors: payment card numbers and SSN/SIN lookalikes.

use super::text::luhn;
use super::{uri_path, Finding, FnRule, ResponseRule};
use crate::vega::model::{HttpRequest, HttpResponse};
use regex::Regex;
use std::sync::OnceLock;

pub fn register(v: &mut Vec<Box<dyn ResponseRule>>) {
    v.push(Box::new(FnRule {
        id: "vpii-cc",
        name: "Credit Card Identification",
        f: credit_cards,
    }));
    v.push(Box::new(FnRule {
        id: "vpii-ssnsin",
        name: "Social Security/Insurance Number Detector",
        f: ssn_sin,
    }));
}

/// The original patterns repeat the digit-group separator with a backreference;
/// the `regex` crate has none, so expand one alternative per separator.
fn per_sep(f: impl Fn(&str) -> String) -> String {
    ["", "-", " "]
        .iter()
        .map(|s| f(s))
        .collect::<Vec<_>>()
        .join("|")
}

fn card_regex() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        let a = per_sep(|s| {
            format!(r"(?:[453][0-9]{{3}}|6011){s}[0-9]{{4}}{s}[0-9]{{4}}{s}[0-9]{{4}}")
        });
        let b = per_sep(|s| format!(r"3[0-9]{{3}}{s}[0-9]{{6}}{s}[0-9]{{4,5}}"));
        Regex::new(&format!(r"(?-u:\b)(?:{a}|{b}|4[0-9]{{12}})(?-u:\b)")).expect("card regex")
    })
}

fn credit_cards(req: &HttpRequest, res: &HttpResponse, out: &mut Vec<Finding>) {
    let cards: Vec<&str> = card_regex()
        .find_iter(&res.body)
        .map(|m| m.as_str())
        .filter(|c| luhn(c))
        .collect();
    if !cards.is_empty() {
        let (p, o) = (uri_path(&req.uri), cards.join("\n"));
        out.push(Finding::new("vpii-cc", &p, format!("vpii-cc:{p}{o}"), o));
    }
}

fn nine_digit_regex() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        let alt = per_sep(|s| {
            format!(r"[0-9]{{3}}{s}(?:[0-9]{{3}}{s}[0-9]{{3}}|[0-9]{{2}}{s}[0-9]{{4}})")
        });
        Regex::new(&format!(r"(?-u:\b)(?:{alt})(?-u:\b)")).expect("ssn regex")
    })
}

fn valid_ssn(v: &str) -> bool {
    static R: OnceLock<Regex> = OnceLock::new();
    let re = R.get_or_init(|| {
        let alt = per_sep(|s| {
            format!(r"(?:[0-6][0-9]{{2}}|7[0-6][0-9]|77[0-2]){s}[0-9]{{2}}{s}[0-9]{{4}}")
        });
        Regex::new(&format!("^(?:{alt})$")).expect("ssn validity regex")
    });
    if !re.is_match(v) {
        return false;
    }
    let d: String = v.chars().filter(char::is_ascii_digit).collect();
    !(&d[0..3] == "666" || &d[0..3] == "000" || &d[3..5] == "00" || &d[5..9] == "0000")
}

fn ssn_sin(req: &HttpRequest, res: &HttpResponse, out: &mut Vec<Finding>) {
    let (mut ssn, mut sin) = (Vec::new(), Vec::new());
    for m in nine_digit_regex().find_iter(&res.body).map(|m| m.as_str()) {
        if valid_ssn(m) {
            ssn.push(m);
        }
        if luhn(m) {
            sin.push(m);
        }
    }
    let p = uri_path(&req.uri);
    for (key, hits) in [("vpii-ssnsin-ssn", ssn), ("vpii-ssnsin-sin", sin)] {
        if !hits.is_empty() {
            out.push(Finding::new(key, &p, format!("{key}{p}"), hits.join("\n")));
        }
    }
}
