//! Compact text views of a `Report` for the agent tools and panel. Every view
//! is capped so a single call cannot flood the model's context.

use crate::model::{Finding, Report};
use std::fmt::Write;

pub const MAX_OUT: usize = 6_000;

fn cap(mut s: String) -> String {
    if s.len() > MAX_OUT {
        let cut = core_kit::clip(&s, MAX_OUT).len();
        s.truncate(cut);
        s.push_str("\n... [output capped]");
    }
    s
}

pub fn overview(r: &Report) -> String {
    let mut s = format!(
        "{} [{:?}] {} bytes sha256 {}\n",
        r.path, r.kind, r.size, r.sha256
    );
    for (k, v) in &r.overview {
        let _ = writeln!(s, "{k}: {}", core_kit::clip(v, 300));
    }
    let _ = writeln!(
        s,
        "sections {} imports {} exports {} functions {} strings {} entries {} findings {}",
        r.sections.len(),
        r.imports.len(),
        r.exports.len(),
        r.functions.len(),
        r.strings.len(),
        r.entries.len(),
        r.findings.len()
    );
    for sec in r.sections.iter().take(24) {
        let _ = writeln!(
            s,
            "  {} off={:#x} size={} entropy={:.2} {}",
            sec.name, sec.offset, sec.size, sec.entropy, sec.flags
        );
    }
    if r.truncated {
        s.push_str("(some lists were truncated by caps)\n");
    }
    for l in &r.limitations {
        let _ = writeln!(s, "limit: {l}");
    }
    cap(s)
}

fn matches(text: &str, filter: &str) -> bool {
    filter.is_empty() || text.to_lowercase().contains(&filter.to_lowercase())
}

pub fn strings(r: &Report, filter: &str, max: usize) -> String {
    let mut s = String::new();
    for h in r
        .strings
        .iter()
        .filter(|h| matches(&h.text, filter))
        .take(max)
    {
        let _ = writeln!(s, "{:#x} {}", h.offset, h.text);
    }
    cap(if s.is_empty() {
        "no matching strings".into()
    } else {
        s
    })
}

pub fn imports(r: &Report, filter: &str) -> String {
    let mut s = String::new();
    for i in r
        .imports
        .iter()
        .filter(|i| matches(&format!("{}{}", i.library, i.name), filter))
    {
        if i.library.is_empty() {
            let _ = writeln!(s, "{}", i.name);
        } else {
            let _ = writeln!(s, "{}!{}", i.library, i.name);
        }
    }
    for e in r
        .exports
        .iter()
        .filter(|e| matches(&e.name, filter))
        .take(200)
    {
        let _ = writeln!(s, "export {} @{:#x}", e.name, e.address);
    }
    cap(if s.is_empty() {
        "no matching imports/exports".into()
    } else {
        s
    })
}

pub fn functions(r: &Report, filter: &str, max: usize) -> String {
    let mut s = String::new();
    for f in r
        .functions
        .iter()
        .filter(|f| matches(&f.name, filter))
        .take(max)
    {
        let _ = writeln!(s, "{} @{:#x} size={}", f.name, f.address, f.size);
    }
    cap(if s.is_empty() {
        "no matching functions".into()
    } else {
        s
    })
}

pub fn finding_line(f: &Finding) -> String {
    let ev: Vec<String> = f
        .evidence
        .iter()
        .take(2)
        .map(|e| match e.offset {
            Some(o) => format!("{}@{:#x}: {}", e.source, o, core_kit::clip(&e.snippet, 70)),
            None => format!("{}: {}", e.source, core_kit::clip(&e.snippet, 70)),
        })
        .collect();
    let lim = f
        .limitations
        .first()
        .map(|l| format!(" | limit: {l}"))
        .unwrap_or_default();
    format!(
        "[{:?}/{:?}] {} ({}) {}{}",
        f.severity,
        f.confidence,
        f.title,
        f.category,
        ev.join(" ; "),
        lim
    )
}

pub fn findings(r: &Report, filter: &str) -> String {
    let mut fs: Vec<&Finding> = r
        .findings
        .iter()
        .filter(|f| matches(&format!("{}{}", f.title, f.category), filter))
        .collect();
    fs.sort_by_key(|f| std::cmp::Reverse(f.severity));
    let s: String = fs.iter().take(60).map(|f| finding_line(f) + "\n").collect();
    cap(if s.is_empty() {
        "no matching findings".into()
    } else {
        s
    })
}

pub fn entries(r: &Report, filter: &str, max: usize) -> String {
    let s: String = r
        .entries
        .iter()
        .filter(|e| matches(e, filter))
        .take(max)
        .map(|e| format!("{e}\n"))
        .collect();
    cap(if s.is_empty() {
        "no matching entries".into()
    } else {
        s
    })
}
