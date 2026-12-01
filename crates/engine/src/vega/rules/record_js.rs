//! One-shot recorder: runs every original JS module through the boa host over the
//! corpus and writes `parity/*.json`. Deleted together with the JS runtime.

use crate::vega::alerts::AlertRegistry;
use crate::vega::fingerprint::ResponseFingerprint;
use crate::vega::injection_host::{build_altered_request, InjectionModuleHost, PlanStep, RoundKind};
use crate::vega::js_runtime::JsModuleHost;
use crate::vega::model::{Alert, HttpRequest, HttpResponse, PathState};
use crate::vega::rules::fixture::{fixture_path, serve, InjCase, JsOut, Out, PassiveCase, ServerRule};
use std::collections::BTreeMap;

fn find_source(module: &str) -> String {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/vega/scripts/modules");
    for sub in ["response", "injection", "modern"] {
        if let Ok(s) = std::fs::read_to_string(root.join(sub).join(format!("{module}.js"))) {
            return s;
        }
    }
    panic!("no JS module {module}");
}

fn to_out(a: &Alert) -> Out {
    Out {
        type_key: a.type_key.clone(),
        resource: a.resource.clone(),
        key: a.key.clone(),
        output: a.output.clone(),
        detection_type: a.detection_type.clone(),
    }
}

fn run_passive(c: &PassiveCase) -> JsOut {
    let host = JsModuleHost::new(AlertRegistry::default());
    match host.run_response_module(&find_source(&c.module), &c.request, &c.response) {
        Ok(r) => JsOut { alerts: r.alerts.iter().map(to_out).collect(), ..Default::default() },
        Err(e) => JsOut { error: Some(e), ..Default::default() },
    }
}

fn run_injection(c: &InjCase) -> JsOut {
    match drive(&find_source(&c.module), &c.ps, &c.baseline, &c.rules, &c.default) {
        Ok(o) => o,
        Err(e) => JsOut { error: Some(e), ..Default::default() },
    }
}

/// Mirrors `ScanEngine::run_injection_with_baseline`, with the fake server as the network.
fn drive(src: &str, ps: &PathState, base: &HttpResponse, rules: &[ServerRule], dflt: &HttpResponse) -> Result<JsOut, String> {
    let host = InjectionModuleHost::new(AlertRegistry::default());
    let bfp = ResponseFingerprint::compute(base).raw();
    let (mut sreq, mut sres, mut fps) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
    let mut round = host.run_round(src, ps, bfp, base, &sreq, &sres, &fps, "{}", RoundKind::Init)?;
    let mut sent: Vec<HttpRequest> = Vec::new();
    let mut fetched = 0usize;
    for _ in 0..64 {
        let mut fresh: Vec<u32> = Vec::new();
        for step in &round.plan {
            let idx = step.index();
            if sres.contains_key(&idx) || fetched >= 96 {
                continue;
            }
            let req = match step {
                PlanStep::Altered { payload, append, .. } => build_altered_request(ps, payload, *append)?,
                PlanStep::Request { method, uri, headers, body, .. } => HttpRequest {
                    method: if method.is_empty() { "GET".into() } else { method.clone() },
                    uri: uri.clone(),
                    headers: headers.clone(),
                    body: body.clone(),
                },
            };
            let res = serve(rules, dflt, &req);
            fps.insert(idx, ResponseFingerprint::compute(&res).raw());
            sent.push(req.clone());
            sreq.insert(idx, req);
            sres.insert(idx, res);
            fresh.push(idx);
            fetched += 1;
        }
        if fresh.is_empty() {
            break;
        }
        round = host.run_round(src, ps, bfp, base, &sreq, &sres, &fps, &round.scratch, RoundKind::Process(fresh))?;
    }
    let (r, checks) = host.finalize(&round.scratch);
    Ok(JsOut { alerts: r.alerts.iter().map(to_out).collect(), error: None, requests: sent, checks })
}

#[test]
#[ignore = "one-shot recorder; run with --ignored"]
fn record_js_fixtures() {
    let mut passive = crate::vega::rules::corpus_passive::passive();
    for c in &mut passive {
        c.js = run_passive(c);
    }
    let mut inj = crate::vega::rules::corpus_inject::injection();
    for c in &mut inj {
        c.js = run_injection(c);
    }
    let p = serde_json::to_string_pretty(&passive).unwrap();
    let i = serde_json::to_string_pretty(&inj).unwrap();
    std::fs::write(fixture_path("passive.json"), p).unwrap();
    std::fs::write(fixture_path("injection.json"), i).unwrap();
    for c in &passive {
        eprintln!("P {}/{} -> {:?} err={:?}", c.module, c.name, c.js.alerts.iter().map(|a| a.type_key.as_str()).collect::<Vec<_>>(), c.js.error.as_deref().map(|e| &e[..e.len().min(60)]));
    }
    for c in &inj {
        eprintln!("I {}/{} -> {:?} reqs={} checks={:?} err={:?}", c.module, c.name, c.js.alerts.iter().map(|a| a.type_key.as_str()).collect::<Vec<_>>(), c.js.requests.len(), c.js.checks, c.js.error.as_deref().map(|e| &e[..e.len().min(60)]));
    }
}
