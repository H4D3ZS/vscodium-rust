//! Parity tests: every Rust rule must reproduce what Vega's original JavaScript
//! module produced on the recorded corpus (`parity/*.json`). Cases carrying
//! `intended` are those where the JS host was degraded (missing shim API, a JS
//! bug, a throw); there the rule is held to the intended alert types instead.

use super::fixture::{fixture_path, serve, InjCase, Out, PassiveCase};
use super::{run_with, Finding, Registry};

fn out(f: &Finding) -> Out {
    Out {
        type_key: f.type_key.clone(),
        resource: f.resource.clone(),
        key: f.key.clone(),
        output: f.output.clone(),
        detection_type: f.detection_type.clone(),
    }
}

fn sorted_keys(f: &[Finding]) -> Vec<String> {
    let mut v: Vec<String> = f.iter().map(|x| x.type_key.clone()).collect();
    v.sort();
    v
}

fn sorted(v: &[String]) -> Vec<String> {
    let mut v = v.to_vec();
    v.sort();
    v
}

fn load<T: serde::de::DeserializeOwned>(name: &str) -> Vec<T> {
    let text = std::fs::read_to_string(fixture_path(name)).expect("fixture file");
    serde_json::from_str(&text).expect("fixture json")
}

/// Compare findings to the recorded JS alerts field by field.
fn assert_exact(label: &str, got: &[Finding], want: &[Out]) {
    let got: Vec<Out> = got.iter().map(out).collect();
    assert_eq!(
        got, want,
        "{label}: Rust findings differ from the recorded JS findings"
    );
}

#[test]
fn passive_rules_match_recorded_js() {
    let reg = Registry::builtin();
    let cases: Vec<PassiveCase> = load("passive.json");
    let mut differs = 0;
    for c in &cases {
        let label = format!("{}/{}", c.module, c.name);
        let rule = reg
            .response_rule(&c.module)
            .unwrap_or_else(|| panic!("no rule {}", c.module));
        let mut got = Vec::new();
        rule.check(&c.request, &c.response, &mut got);
        match &c.intended {
            Some(want) => {
                assert_eq!(
                    sorted_keys(&got),
                    sorted(want),
                    "{label}: intended alert types"
                );
                let js: Vec<String> = c.js.alerts.iter().map(|a| a.type_key.clone()).collect();
                if c.js.error.is_some() || sorted(&js) != sorted(want) {
                    differs += 1;
                }
            }
            None => {
                assert!(
                    c.js.error.is_none(),
                    "{label}: JS errored but no intended result recorded"
                );
                assert_exact(&label, &got, &c.js.alerts);
            }
        }
    }
    eprintln!(
        "passive: {} cases, {differs} where the JS host was degraded",
        cases.len()
    );
}

#[test]
fn injection_rules_match_recorded_js() {
    let reg = Registry::builtin();
    let cases: Vec<InjCase> = load("injection.json");
    let mut differs = 0;
    for c in &cases {
        let label = format!("{}/{}", c.module, c.name);
        let rule = reg
            .injection_rule(&c.module)
            .unwrap_or_else(|| panic!("no rule {}", c.module));
        let run = run_with(rule, &c.ps, c.baseline.clone(), |r| {
            serve(&c.rules, &c.default, r)
        });
        match &c.intended {
            Some(want) => {
                assert_eq!(
                    sorted_keys(&run.findings),
                    sorted(want),
                    "{label}: intended alert types"
                );
                let js: Vec<String> = c.js.alerts.iter().map(|a| a.type_key.clone()).collect();
                if c.js.error.is_some() || sorted(&js) != sorted(want) {
                    differs += 1;
                }
            }
            None => {
                assert!(
                    c.js.error.is_none(),
                    "{label}: JS errored but no intended result recorded"
                );
                assert_exact(&label, &run.findings, &c.js.alerts);
                assert_eq!(
                    run.sent.len(),
                    c.js.requests.len(),
                    "{label}: request count"
                );
                for (i, (a, b)) in run.sent.iter().zip(&c.js.requests).enumerate() {
                    assert_eq!(
                        (&a.method, &a.uri, &a.headers, &a.body),
                        (&b.method, &b.uri, &b.headers, &b.body),
                        "{label}: request #{i}"
                    );
                }
                assert_eq!(run.checks, c.js.checks, "{label}: response checks");
            }
        }
    }
    eprintln!(
        "injection: {} cases, {differs} where the JS host was degraded",
        cases.len()
    );
}

#[test]
fn registry_covers_every_original_module() {
    let reg = Registry::builtin();
    assert_eq!(
        reg.response.len(),
        29,
        "28 response modules + the modern SSRF probe"
    );
    assert_eq!(reg.injection.len(), 18);
    assert!(
        reg.injection
            .iter()
            .filter(|r| !r.default_enabled())
            .count()
            == 5
    );
}
