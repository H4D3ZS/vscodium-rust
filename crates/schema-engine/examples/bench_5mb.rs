//! `cargo run --release --example bench_5mb` — parse + validate a ~5 MB JSON document.

use schema_engine::json_parser::{parse, Options};
use schema_engine::validate::{validate, Options as VOpts};
use schema_engine::Registry;
use std::time::Instant;

fn main() {
    let schema = serde_json::json!({
        "type": "object",
        "required": ["items"],
        "properties": {
            "items": { "type": "array", "items": { "$ref": "#/$defs/item" } }
        },
        "$defs": { "item": {
            "type": "object",
            "required": ["id", "name"],
            "additionalProperties": false,
            "properties": {
                "id": { "type": "integer", "minimum": 0 },
                "name": { "type": "string", "pattern": "^item-[0-9]+$", "maxLength": 32 },
                "tags": { "type": "array", "items": { "enum": ["a", "b", "c"] }, "uniqueItems": true },
                "nested": { "anyOf": [{ "type": "null" }, { "type": "object", "properties": { "x": { "type": "number" } } }] }
            }
        } }
    });
    let mut doc = String::from("{\"items\":[");
    let mut i = 0;
    while doc.len() < 5 * 1024 * 1024 {
        if i > 0 {
            doc.push(',');
        }
        // every 5000th item has a wrong type so error reporting is exercised
        let id = if i % 5000 == 0 { "\"bad\"".to_string() } else { i.to_string() };
        doc.push_str(&format!("{{\"id\":{id},\"name\":\"item-{i}\",\"tags\":[\"a\",\"b\"],\"nested\":{{\"x\":{i}.5}}}}"));
        i += 1;
    }
    doc.push_str("]}");
    let mut reg = Registry::new();
    reg.add("memory://bench", schema).unwrap();

    let t0 = Instant::now();
    let parsed = parse(&doc, Options::JSON);
    let t_parse = t0.elapsed();
    let root = parsed.root.expect("parses");
    let t1 = Instant::now();
    let report = validate(&reg, "memory://bench", &root, &VOpts::default()).unwrap();
    let t_validate = t1.elapsed();
    println!(
        "size={:.2} MiB items={} parse={:?} validate={:?} total={:?} problems={} syntax_errors={}",
        doc.len() as f64 / 1048576.0,
        i,
        t_parse,
        t_validate,
        t0.elapsed(),
        report.problems.len(),
        parsed.errors.len()
    );
}
