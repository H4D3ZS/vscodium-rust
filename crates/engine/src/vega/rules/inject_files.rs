//! File-inclusion rules: local file include (path traversal probes) and remote file include.

use super::session::BASELINE;
use super::{uri_path, Finding, FnInj, InjectionRule, Probe, Session};

pub fn register(v: &mut Vec<Box<dyn InjectionRule>>) {
    v.push(Box::new(FnInj {
        id: "local-file-include",
        name: "Local File Include Checks",
        enabled: true,
        start: lfi_start,
        on: lfi_on,
    }));
    v.push(Box::new(FnInj {
        id: "remote-file-include",
        name: "Remote File Include Checks",
        enabled: true,
        start: rfi_start,
        on: rfi_on,
    }));
}

#[derive(Clone, Copy)]
enum Style {
    Unix,
    Windows,
    Evasion1,
    Evasion2,
}

fn seq(n: usize, style: Style) -> String {
    let unit = match style {
        Style::Unix => "../",
        Style::Windows => "..\\",
        Style::Evasion1 => "....//",
        Style::Evasion2 => "....\\\\",
    };
    unit.repeat(n)
}

/// Traversal payloads, in the order they are tried. The last one (`/./`) is the
/// path-fingerprint probe, judged by comparison with the baseline page.
fn payloads() -> Vec<String> {
    use Style::{Evasion1 as E1, Evasion2 as E2, Unix as U, Windows as W};
    let mut v: Vec<String> = vec![
        format!("/{}etc/passwd", seq(12, U)),
        format!("/{}etc/passwd\0", seq(12, U)),
        "/etc/passwd".into(),
        "/etc/passwd\0".into(),
        "file:/etc/passwd".into(),
        "file:/etc/passwd\0".into(),
        format!("{}etc\\passwd", seq(12, W)),
        format!("\\{}etc\\passwd", seq(12, W)),
        format!("file:{}etc\\passwd", seq(12, W)),
        format!("file:\\{}etc\\passwd", seq(12, W)),
        format!("{}etc/passwd", seq(12, E1)),
        format!("/{}etc/passwd", seq(12, E1)),
        format!("//../{}etc/passwd", seq(12, E1)),
        format!("{}etc\\passwd", seq(12, E2)),
        format!("\\{}etc\\passwd", seq(12, E2)),
        format!("\\\\..\\{}etc\\passwd", seq(12, E2)),
        "C:\\boot.ini".into(),
        "C:/boot.ini".into(),
        format!("{}boot.ini", seq(12, W)),
        "file:/C:/boot.ini".into(),
        "file:/C:\\boot.ini".into(),
        "file:/boot.ini".into(),
        "C:/windows/win.ini".into(),
        "C:\\windows\\win.ini".into(),
        "file:/C:/windows/win.ini".into(),
        "file:/C:/windows/win.ini".into(),
        format!("{}/windows/win.ini", seq(12, W)),
        format!("{}WEB-INF/web.xml", seq(2, U)),
        format!("/{}WEB-INF/web.xml", seq(2, U)),
        format!("{}WEB-INF\\web.xml", seq(2, W)),
        format!("\\{}WEB-INF\\web.xml", seq(2, W)),
        format!("{}WEB-INF/web.xml", seq(2, W)),
        "WEB-INF/web.xml".into(),
        "/WEB-INF/web.xml".into(),
        "WEB-INF\\web.xml".into(),
        "\\WEB-INF\\web.xml".into(),
        format!("{}WEB-INF/web.xml", seq(2, E1)),
        format!("/{}WEB-INF/web.xml", seq(2, E1)),
        format!("//..{}WEB-INF/web.xml", seq(2, E1)),
    ];
    v.extend(
        [1, 3, 4, 5]
            .iter()
            .map(|&n| format!("/{}WEB-INF/web.xml", seq(n, U))),
    );
    v.extend(
        [1, 3, 4, 5]
            .iter()
            .map(|&n| format!("\\{}WEB-INF\\web.xml", seq(n, W))),
    );
    v.push("/./".into());
    v
}

fn lfi_probe(s: &Session, idx: usize) -> Vec<Probe> {
    let all = payloads();
    s.altered(&all[idx], false)
        .map(|req| Probe {
            index: idx as u32,
            req,
        })
        .into_iter()
        .collect()
}

fn lfi_start(s: &mut Session) -> Vec<Probe> {
    if s.is_parametric() {
        lfi_probe(s, 0)
    } else {
        Vec::new()
    }
}

/// `Some(alert type)` when saved response `idx` shows a file include.
fn lfi_verdict(s: &mut Session, idx: u32, last: u32) -> Option<&'static str> {
    if idx == last {
        if s.fp_match(idx as i64, BASELINE) {
            return None;
        }
        s.response_check(idx);
        return Some("vinfo-differential-lfi");
    }
    let body = &s.res(idx).body;
    let hit = re!(r"root:.:0:0").is_match(body)
        || ["[boot loader]", "; for 16-bit app support", "<web-app"]
            .iter()
            .any(|m| body.contains(m));
    hit.then_some("vinfo-lfi")
}

fn lfi_on(s: &mut Session, idx: u32) -> Vec<Probe> {
    if s.failed() {
        return Vec::new();
    }
    if s.res(idx).fetch_fail {
        s.set_failed();
        return Vec::new();
    }
    s.incr_count();
    let total = payloads().len();
    match lfi_verdict(s, idx, total as u32 - 1) {
        Some(kind) => {
            let p = uri_path(&s.req(idx).uri);
            let key = format!("vinfo-lfi:{p}{}", s.param_name());
            let out = s.res(idx).body.clone();
            s.alert(Finding::new(kind, &p, key, out));
            Vec::new()
        }
        None if (idx as usize) + 1 < total => lfi_probe(s, idx as usize + 1),
        None => Vec::new(),
    }
}

const RFI_PAYLOADS: [&str; 5] = [
    "http://www.google.com/humans.txt",
    "htTp://www.google.com/humans.txt",
    "hthttpttp://www.google.com/humans.txt",
    "hthttp://tp://www.google.com/humans.txt",
    "www.google.com/humans.txt",
];

fn rfi_start(s: &mut Session) -> Vec<Probe> {
    if !s.is_parametric() {
        return Vec::new();
    }
    let probes: Vec<Option<Probe>> = RFI_PAYLOADS
        .iter()
        .enumerate()
        .map(|(i, p)| {
            s.altered(p, false).map(|req| Probe {
                index: i as u32,
                req,
            })
        })
        .collect();
    probes.into_iter().flatten().collect()
}

fn rfi_on(s: &mut Session, idx: u32) -> Vec<Probe> {
    let marker = "Google is built by a large team of engineers, designers, researchers, robots";
    if s.res(idx).body.contains(marker) {
        let p = uri_path(&s.req(idx).uri);
        let key = format!("vinfo-rfi:{p}{}", s.param_name());
        if !s.alert_exists(&key) {
            let out = s.res(idx).body.clone();
            s.alert(Finding::new("vinfo-rfi", &p, key, out));
        }
    }
    Vec::new()
}
