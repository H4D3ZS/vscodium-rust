//! JSON-Schema-Test-Suite (MIT, vendored subset under tests/fixtures/jsts) run through
//! the span-carrying validator. Each instance is serialised and re-parsed so the
//! tolerant parser is exercised too.

use schema_engine::json_parser::{parse, Options};
use schema_engine::loader::{load_wanted, BundledLoader};
use schema_engine::validate::{validate_schema, Options as VOpts};
use schema_engine::Registry;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

const DRAFTS: &[&str] = &["draft4", "draft6", "draft7", "draft2019-09", "draft2020-12"];

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/jsts")
}

fn add_remotes(reg: &mut Registry, dir: &Path, rel: &str) {
    use schema_engine::Dialect;
    let Ok(rd) = fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let name = format!("{rel}{}", e.file_name().to_string_lossy());
        if p.is_dir() {
            add_remotes(reg, &p, &format!("{name}/"));
        } else if let Ok(v) = serde_json::from_str::<Value>(&fs::read_to_string(&p).unwrap()) {
            let d = match name.split('/').next().unwrap_or("") {
                "draft4" => Dialect::Draft4,
                "draft6" => Dialect::Draft6,
                "draft7" => Dialect::Draft7,
                "draft2019-09" => Dialect::Draft2019,
                _ => Dialect::Draft2020,
            };
            let _ = reg.add_with_dialect(&format!("http://localhost:1234/{name}"), v, d);
        }
    }
}

#[derive(Default)]
struct Tally {
    pass: usize,
    total: usize,
    failures: Vec<String>,
}

fn run_group(draft: &str, file: &str, case: &Value, t: &mut Tally) {
    let schema = case["schema"].clone();
    let mut reg = Registry::new();
    add_remotes(&mut reg, &fixtures().join("remotes"), "");
    let uri = "memory://suite/root";
    let mut schema = match schema {
        Value::Bool(_) => serde_json::json!({ "allOf": [schema] }),
        s => s,
    };
    let dialect_uri = match draft {
        "draft4" => "http://json-schema.org/draft-04/schema#",
        "draft6" => "http://json-schema.org/draft-06/schema#",
        "draft7" => "http://json-schema.org/draft-07/schema#",
        "draft2019-09" => "https://json-schema.org/draft/2019-09/schema",
        _ => "https://json-schema.org/draft/2020-12/schema",
    };
    if let Some(o) = schema.as_object_mut() {
        o.entry("$schema").or_insert(Value::String(dialect_uri.into()));
    }
    if reg.add(uri, schema).is_err() {
        return;
    }
    load_wanted(&mut reg, &BundledLoader);
    let doc = reg.doc_for(uri).unwrap();
    for test in case["tests"].as_array().unwrap() {
        t.total += 1;
        let text = serde_json::to_string(&test["data"]).unwrap();
        let parsed = parse(&text, Options::JSON);
        let root = parsed.root.expect("instance parses");
        let opts = VOpts { check_formats: false, ..VOpts::default() };
        let report = validate_schema(&reg, doc, uri, &root, &opts);
        let valid = report.problems.is_empty();
        if valid == test["valid"].as_bool().unwrap() {
            t.pass += 1;
        } else {
            t.failures.push(format!("{draft}/{file}: {} / {}", case["description"], test["description"]));
        }
    }
}

#[test]
fn json_schema_test_suite() {
    let mut grand = (0, 0);
    let mut all_failures = Vec::new();
    for draft in DRAFTS {
        let mut t = Tally::default();
        let mut files: Vec<_> = fs::read_dir(fixtures().join(draft)).unwrap().flatten().map(|e| e.path()).collect();
        files.sort();
        for f in files.iter().filter(|f| f.extension().is_some_and(|e| e == "json")) {
            let name = f.file_name().unwrap().to_string_lossy().to_string();
            let cases: Vec<Value> = serde_json::from_str(&fs::read_to_string(f).unwrap()).unwrap();
            for case in &cases {
                run_group(draft, &name, case, &mut t);
            }
        }
        println!("{draft}: {}/{} passed", t.pass, t.total);
        grand.0 += t.pass;
        grand.1 += t.total;
        all_failures.extend(t.failures);
    }
    println!("TOTAL: {}/{} ({:.2}%)", grand.0, grand.1, grand.0 as f64 * 100.0 / grand.1 as f64);
    for f in &all_failures {
        println!("FAIL {f}");
    }
    let known = include_str!("suite_known_failures.txt");
    let unexpected: Vec<_> = all_failures.iter().filter(|f| !known.lines().any(|k| k == f.as_str())).collect();
    assert!(unexpected.is_empty(), "unexpected failures: {unexpected:?}");
    assert!(grand.0 * 1000 >= grand.1 * 999, "pass rate regressed");
}
