//! SQL injection rules: arithmetic differential, text differential, blind timing.

use super::session::BASELINE as B;
use super::{uri_path, Finding, FnInj, InjectionRule, Probe, Session};

pub fn register(v: &mut Vec<Box<dyn InjectionRule>>) {
    v.push(Box::new(FnInj {
        id: "sql-arithmetic-inject",
        name: "Blind SQL Injection Arithmetic Evaluation Differential Checks",
        enabled: true,
        start: arith_start,
        on: arith_on,
    }));
    v.push(Box::new(FnInj {
        id: "sql-text-injection",
        name: "Blind SQL Text Injection Differential Checks",
        enabled: true,
        start: text_start,
        on: text_on,
    }));
    v.push(Box::new(FnInj {
        id: "sql-timing-injection",
        name: "Blind SQL Injection Timing",
        enabled: false,
        start: timing_start,
        on: timing_on,
    }));
}

fn probe(s: &Session, index: u32, payload: &str, append: bool) -> Vec<Probe> {
    s.altered(payload, append)
        .map(|req| Probe { index, req })
        .into_iter()
        .collect()
}

/// Raise the shared SQL alert for saved request `req_idx`, showing response `out_idx`.
fn sql_alert(s: &mut Session, out_idx: u32, detection: &str) {
    let f = Finding::new(
        "vinfo-sql-inject",
        &uri_path(&s.ps.uri),
        s.sql_key(),
        s.res(out_idx).body.clone(),
    );
    s.alert(f.detection(detection));
}

// ---- arithmetic -----------------------------------------------------------

fn is_numeric(v: &str) -> bool {
    !v.is_empty() && v.chars().all(|c| "01234567890.+-".contains(c))
}

fn arith_start(s: &mut Session) -> Vec<Probe> {
    if !s.is_parametric() || s.alert_exists(&s.sql_key()) {
        return Vec::new();
    }
    let num = is_numeric(&s.param_value());
    let (first, last): ([&str; 3], [&str; 2]) = if num {
        (["-0", "-0-0", "-0-9"], [" - 0 - 0", " 0 0 - -"])
    } else {
        (["9-8", "8-7", "9-1"], ["9 - 1", "9 1 -"])
    };
    let mut out = Vec::new();
    for (i, p) in first.iter().enumerate() {
        out.extend(probe(s, i as u32, p, num));
    }
    for (i, val) in [r#"\'\""#, r#"'""#, r#"\\'\\""#].iter().enumerate() {
        let mut req = s.altered_js(val, true);
        let (s1, s2) = (format!("vega{val}"), format!("vega{val},en"));
        req.add_header("User-Agent", &s1);
        req.add_header("Referer", &s1);
        req.add_header("Accept-Language", &s2);
        out.push(Probe {
            index: 3 + i as u32,
            req,
        });
    }
    for (i, p) in last.iter().enumerate() {
        out.extend(probe(s, 6 + i as u32, p, num));
    }
    out
}

fn arith_on(s: &mut Session, idx: u32) -> Vec<Probe> {
    if s.failed() {
        return Vec::new();
    }
    if s.res(idx).fetch_fail {
        s.set_failed();
        return Vec::new();
    }
    if s.incr_count() < 8 {
        return Vec::new();
    }
    let d = "Blind Arithmetic Evaluation Differential";
    if s.fp_match(0, 1) && !s.fp_match(0, 2) {
        sql_alert(s, 0, d);
        s.response_check(0);
        s.response_check(2);
    }
    if s.fp_match(1, 6) && !s.fp_match(6, 7) {
        sql_alert(s, 7, d);
        s.response_check(6);
        s.response_check(7);
    }
    if !s.fp_match(3, 4) && !s.fp_match(3, 5) {
        sql_alert(s, 4, d);
        s.response_check(3);
        s.response_check(4);
    }
    Vec::new()
}

// ---- text -----------------------------------------------------------------

const TEXT_PROBES: [(&str, bool); 24] = [
    (r#"\'\""#, true),
    (r#"'""#, true),
    (r#"\\'\\""#, true),
    (r#"''''"""""#, true),
    (r#"'"'"'"'""#, true),
    ("' AND 1=1 -- ", true),
    ("' AND 1=2 -- ", true),
    (" AND 1=1 -- ", true),
    (" AND 1=2 -- ", true),
    ("\" AND 1=1 -- ", true),
    ("\" AND 1=2 -- ", true),
    ("'", true),
    ("\\'", true),
    ("''", true),
    ("' UNION SELECT 8, table_name, 'vega' FROM information_schema.taables WHERE taable_name like'%", true),
    ("' UNION SELECT 8, table_name, 'vega' FROM information_schema.tables WHERE table_name like'%", true),
    ("\" UNION SELECT 8, table_name, 'vega' FROM information_schema.taables WHERE taable_name like'%", true),
    ("\" UNION SELECT 8, table_name, 'vega' FROM information_schema.tables WHERE table_name like'%", true),
    ("1 AND 1=1 -- ", false),
    ("1 AND 1=2 -- ", false),
    ("' AND 1=1 -- ", false),
    ("' AND 1=2 -- ", false),
    ("\" AND 1=1 -- ", false),
    ("\" AND 1=2 -- ", false),
];

fn text_start(s: &mut Session) -> Vec<Probe> {
    if !s.is_parametric() || s.alert_exists(&s.sql_key()) {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (i, (p, append)) in TEXT_PROBES.iter().enumerate() {
        out.extend(probe(s, i as u32, p, *append));
    }
    out
}

fn text_on(s: &mut Session, idx: u32) -> Vec<Probe> {
    if s.failed() {
        return Vec::new();
    }
    if s.res(idx).fetch_fail {
        s.set_failed();
        return Vec::new();
    }
    if s.incr_count() < 24 {
        return Vec::new();
    }
    let m = |a: i64, b: i64, s: &Session| s.fp_match(a, b);
    // (condition, alerted response, evidence response, saved responses to re-check)
    let rules: [(bool, u32, &[u32]); 11] = [
        (!m(0, 1, s) && !m(1, 2, s), 1, &[0, 2]),
        (m(1, 4, s) && !m(3, 4, s), 1, &[3, 4]),
        (m(5, B, s) && !m(5, 6, s), 6, &[6]),
        (m(7, B, s) && !m(7, 8, s), 8, &[8]),
        (m(9, B, s) && !m(9, 10, s), 10, &[10]),
        (m(19, B, s) && !m(18, 19, s), 19, &[19]),
        (!m(20, 21, s), 21, &[21]),
        (!m(22, 23, s), 19, &[23]),
        (m(12, 13, s) && !m(11, 12, s), 1, &[12, 13]),
        (m(14, B, s) && !m(14, 15, s), 1, &[15]),
        (m(16, B, s) && !m(17, 16, s), 1, &[16]),
    ];
    for (hit, evidence, checks) in rules {
        if hit {
            sql_alert(s, evidence, "Blind Text Injection Differential");
            checks.iter().for_each(|c| s.response_check(*c));
        }
    }
    Vec::new()
}

// ---- timing ---------------------------------------------------------------

const TIMING: [(&str, bool); 24] = [
    ("1 AND SLEEP(30) -- ", false),
    ("1 OR (SELECT SLEEP(30)) -- ", false),
    ("\" AND SLEEP(30) -- ", true),
    ("' AND SLEEP(30) -- ", true),
    ("\" OR (SELECT SLEEP(30)) -- ", true),
    ("' OR (SELECT SLEEP(30)) -- ", true),
    ("' OR EXISTS(SELECT SLEEP(30)) -- ", true),
    (" OR EXISTS(SELECT SLEEP(30)) -- ", true),
    ("\" OR EEXISTS(SELECT SLEEP(30)) -- ", true),
    (" UNION SELECT SLEEP(30) -- ", true),
    ("' UNION SELECT SLEEP(30) -- ", true),
    ("\" UNION SELECT SLEEP(30) -- ", true),
    ("(1 AND (SELECT SLEEP(30))) -- ", false),
    ("1' AND SLEEP(30) -- ", false),
    ("1\" AND SLEEP(30) -- ", false),
    (" 1 AND (SELECT COUNT(*) from sysusers AS v1, sysusers AS v2, sysusers AS v3, sysusers AS v3, sysusers AS v4, sysusers AS v5, sysusers AS v6, sysusers AS v7, sysusers AS v8, sysusers AS v9, sysusers AS v10, sysusers AS v11, sysusers AS v12, sysusers AS v13, sysusers AS v14, sysusers AS v15, sysusers AS v16, sysusers AS v17, sysusers AS v18, sysusers AS v19, sysusers AS v30) -- ", false),
    ("\" WAITFOR DELAY '00:00:30' -- ", true),
    ("' WAITFOR DELAY '00:00:30' -- ", true),
    ("1 WAITFOR DELAY '00:00:30' --", false),
    ("1 AND 81223=(SELECT 32233 FROM PG_SLEEP(35)) -- ", false),
    ("\" AND 81223=(SELECT 32233 FROM PG_SLEEP(35)) -- ", true),
    ("' AND 81223=(SELECT 32233 FROM PG_SLEEP(35)) -- ", true),
    ("\" AND 81223=(SELECT 32233 FROM PG_SLEEP(35)) --", false),
    ("' AND 81223=(SELECT 32233 FROM PG_SLEEP(35)) --", false),
];

/// Slots 0/1 hold the two quick calibration requests; delay probes start at slot 2.
const TIMING_BASE: u32 = 2;
const SLOW_MS: u64 = 30_000;

fn timing_start(s: &mut Session) -> Vec<Probe> {
    if !s.is_parametric() || s.alert_exists(&s.sql_key()) {
        return Vec::new();
    }
    let mut out = probe(s, 0, "bad1", false);
    out.extend(probe(s, 1, "bad2", false));
    out
}

fn timing_on(s: &mut Session, idx: u32) -> Vec<Probe> {
    if s.res(idx).fetch_fail {
        s.set_failed();
        return Vec::new();
    }
    if s.failed() {
        return Vec::new();
    }
    let key = s.sql_key();
    if idx < TIMING_BASE {
        if s.incr_count() < 2 {
            return Vec::new();
        }
        let avg = (s.res(0).elapsed_ms + s.res(1).elapsed_ms) / 2;
        s.set_prop(&format!("{key}?average"), avg as i64);
        return probe(s, TIMING_BASE, TIMING[0].0, TIMING[0].1);
    }
    let avg = s.prop(&format!("{key}?average"));
    if avg < SLOW_MS as i64 && s.res(idx).elapsed_ms >= SLOW_MS {
        s.set_prop(&format!("{key}?detected"), 1);
    }
    if s.prop(&format!("{key}?detected")) == 1 && s.prop(&format!("{key}?alerted")) == 0 {
        s.set_prop(&format!("{key}?alerted"), 1);
        sql_alert(s, idx, "Blind Timing Analysis Checks");
        return Vec::new();
    }
    let next = (idx - TIMING_BASE) as usize + 1;
    if next < TIMING.len() && !s.alert_exists(&key) {
        return probe(s, TIMING_BASE + next as u32, TIMING[next].0, TIMING[next].1);
    }
    Vec::new()
}
