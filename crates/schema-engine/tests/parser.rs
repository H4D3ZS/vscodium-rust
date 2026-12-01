use schema_engine::ast::Kind;
use schema_engine::json_parser::{parse, Options};

#[test]
fn jsonc_comments_and_trailing_commas() {
    let t = "{\n // c\n \"a\": [1, 2,], /* x */ \"b\": null,\n}";
    let p = parse(t, Options::JSONC);
    assert!(p.errors.is_empty(), "{:?}", p.errors);
    assert_eq!(p.comments.len(), 2);
    assert_eq!(p.root.unwrap().to_value(), serde_json::json!({"a": [1, 2], "b": null}));
}

#[test]
fn strict_json_flags_comments_and_trailing_commas() {
    let p = parse("{\"a\": 1, // x\n}", Options::JSON);
    let msgs: Vec<_> = p.errors.iter().map(|e| e.message.as_str()).collect();
    assert!(msgs.iter().any(|m| m.contains("Comments")), "{msgs:?}");
    assert!(msgs.iter().any(|m| m.contains("Trailing comma")), "{msgs:?}");
}

#[test]
fn recovers_from_missing_value_and_comma() {
    let t = "{\"a\": , \"b\": 1 \"c\": 2";
    let p = parse(t, Options::JSON);
    let root = p.root.unwrap();
    assert_eq!(root.get("b").unwrap().to_value(), serde_json::json!(1));
    assert_eq!(root.get("c").unwrap().to_value(), serde_json::json!(2));
    assert!(p.errors.len() >= 2);
}

#[test]
fn spans_are_byte_offsets_with_multibyte_text() {
    let t = "{\"é\": \"日本\"}";
    let root = parse(t, Options::JSON).root.unwrap();
    let v = root.get("é").unwrap();
    assert_eq!(&t[v.start..v.end], "\"日本\"");
}

#[test]
fn depth_is_bounded() {
    let t = "[".repeat(5000);
    let p = parse(&t, Options::JSON);
    assert!(p.errors.iter().any(|e| e.message.contains("nesting")));
}

#[test]
fn unicode_escapes_and_surrogates() {
    let p = parse(r#""é😀""#, Options::JSON);
    assert!(matches!(p.root.unwrap().kind, Kind::String(s) if s == "é😀"));
}
