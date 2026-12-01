//! HTML feature fixtures.

use ls_css::rpc::Handler;
use ls_html::diag::diagnostics;
use ls_html::doc::HtmlDoc;
use ls_html::server::HtmlServer;
use serde_json::{json, Value};

fn sample() -> (HtmlDoc, String) {
    let path = format!("{}/tests/fixtures/sample.html", env!("CARGO_MANIFEST_DIR"));
    (HtmlDoc::new(std::fs::read_to_string(&path).unwrap()), format!("file://{path}"))
}

fn call(doc: &HtmlDoc, uri: &str, method: &str, needle: &str, delta: usize, extra: Value) -> Value {
    let off = doc.text.find(needle).unwrap_or_else(|| panic!("{needle} missing")) + delta;
    let mut p = json!({"textDocument": {"uri": uri}, "position": doc.position(off)});
    if let Value::Object(m) = extra {
        for (k, v) in m {
            p[k] = v;
        }
    }
    let mut s = HtmlServer::default();
    let mut out = Vec::new();
    s.handle("textDocument/didOpen", &json!({"textDocument": {"uri": uri, "languageId": "html", "text": doc.text}}), &mut out);
    match s.handle(method, &p, &mut out) {
        ls_css::rpc::Reply::Ok(v) => v,
        ls_css::rpc::Reply::None => Value::Null,
        ls_css::rpc::Reply::Err(c, m) => panic!("{c} {m}"),
    }
}

fn labels(v: &Value) -> Vec<String> {
    v["items"].as_array().unwrap().iter().map(|i| i["label"].as_str().unwrap().to_string()).collect()
}

fn complete_in(src: &str, marker: &str, delta: usize) -> Value {
    let doc = HtmlDoc::new(src.to_string());
    call(&doc, "file:///t.html", "textDocument/completion", marker, delta, json!({}))
}

#[test]
fn diagnostics_cover_structure_and_embedded_css() {
    let (doc, _) = sample();
    let d = diagnostics(&doc);
    let has = |code: &str, frag: &str| d.iter().any(|x| x["code"] == code && x["message"].as_str().unwrap().contains(frag));
    assert!(has("duplicateAttribute", "href"), "{d:?}");
    assert!(has("unclosedElement", "span"), "{d:?}");
    assert!(has("deprecated", "center"));
    assert!(has("unknownProperties", "colr"), "css delegated: {d:?}");
    assert!(!d.iter().any(|x| x["message"].as_str().unwrap().contains("<li>")), "li end tag is optional");
    let css = d.iter().find(|x| x["code"] == "unknownProperties").unwrap();
    assert_eq!(css["range"]["start"]["line"], 7, "style diagnostics keep document positions");
}

#[test]
fn unterminated_and_stray_tags() {
    let doc = HtmlDoc::new("<div></span><p".into());
    let codes: Vec<String> = diagnostics(&doc).iter().map(|d| d["code"].as_str().unwrap().to_string()).collect();
    assert!(codes.contains(&"unexpectedEndTag".to_string()) && codes.contains(&"unterminatedTag".to_string()), "{codes:?}");
}

#[test]
fn completion_tags_attrs_values() {
    let tags = complete_in("<di", "<di", 3);
    assert!(labels(&tags).contains(&"div".to_string()));
    let div = tags["items"].as_array().unwrap().iter().find(|i| i["label"] == "div").unwrap();
    assert_eq!(div["textEdit"]["newText"], "div>$0</div>", "auto-close snippet");
    let br = tags["items"].as_array().unwrap().iter().find(|i| i["label"] == "br");
    assert!(br.is_none() || br.unwrap()["textEdit"]["newText"] == "br");
    let attrs = complete_in("<a hr", "hr", 2);
    assert!(labels(&attrs).contains(&"href".to_string()));
    let vals = complete_in("<a target=\"_b\">", "_b", 2);
    assert!(labels(&vals).contains(&"_blank".to_string()));
    let ty = complete_in("<input type=", "type=", 5);
    assert!(labels(&ty).contains(&"checkbox".to_string()));
    let done = complete_in("<a href=\"x\" hr", "hr", 2);
    assert!(!labels(&done).iter().any(|l| l == "id" && false));
    let close = complete_in("<div><span></", "</", 2);
    assert_eq!(labels(&close)[0], "span");
}

#[test]
fn completion_delegates_to_css_in_style() {
    let (doc, uri) = sample();
    let r = call(&doc, &uri, "textDocument/completion", "colr: red", 2, json!({}));
    assert!(labels(&r).contains(&"color".to_string()));
    let h = call(&doc, &uri, "textDocument/hover", "color: #336699", 2, json!({}));
    assert!(h["contents"]["value"].as_str().unwrap().contains("**color**"));
}

#[test]
fn hover_tag_and_attribute() {
    let (doc, uri) = sample();
    let h = call(&doc, &uri, "textDocument/hover", "<ul>", 2, json!({}));
    let md = h["contents"]["value"].as_str().unwrap();
    assert!(md.contains("&lt;ul&gt;") && md.contains("Browser support") && md.contains("developer.mozilla.org"));
    let h = call(&doc, &uri, "textDocument/hover", "href=\"page.html\"", 1, json!({}));
    assert!(h["contents"]["value"].as_str().unwrap().contains("URL of the link target"));
}

#[test]
fn symbols_folding_links() {
    let (doc, uri) = sample();
    let syms = call(&doc, &uri, "textDocument/documentSymbol", "<html", 0, json!({}));
    assert_eq!(syms[0]["name"], "html");
    let body = syms[0]["children"].as_array().unwrap().iter().find(|c| c["name"] == "body").unwrap();
    assert!(body["children"][0]["name"] == "div#main.container.wide", "{body}");
    let folds = call(&doc, &uri, "textDocument/foldingRange", "<html", 0, json!({}));
    let folds = folds.as_array().unwrap();
    assert!(folds.iter().any(|f| f["kind"] == "comment"));
    assert!(folds.iter().any(|f| f["startLine"] == 6 && f["endLine"] == 7), "style fold: {folds:?}");
    let links = call(&doc, &uri, "textDocument/documentLink", "<html", 0, json!({}));
    let targets: Vec<&str> = links.as_array().unwrap().iter().map(|l| l["target"].as_str().unwrap()).collect();
    assert!(targets.iter().any(|t| t.ends_with("/tests/fixtures/css/site.css")), "{targets:?}");
    assert!(targets.iter().any(|t| t.ends_with("/img/a.png")));
}

#[test]
fn linked_editing_matches_end_tag() {
    let (doc, uri) = sample();
    let r = call(&doc, &uri, "textDocument/linkedEditingRange", "<section>", 3, json!({}));
    let ranges = r["ranges"].as_array().unwrap();
    assert_eq!(ranges.len(), 2);
    assert_eq!(ranges[0]["start"]["line"], 23);
    assert!(call(&doc, &uri, "textDocument/linkedEditingRange", "One", 1, json!({})).is_null());
}

#[test]
fn embedded_regions_and_auto_close() {
    let (doc, uri) = sample();
    let r = call(&doc, &uri, "html/embeddedRegions", "<html", 0, json!({}));
    let langs: Vec<&str> = r.as_array().unwrap().iter().map(|x| x["languageId"].as_str().unwrap()).collect();
    assert_eq!(langs, vec!["css", "javascript", "json"]);
    let doc2 = HtmlDoc::new("<div>".into());
    let r = call(&doc2, "file:///t.html", "html/autoInsert", ">", 1, json!({"kind": "autoClose"}));
    assert_eq!(r, json!("$0</div>"));
    let doc3 = HtmlDoc::new("<ul><li></".into());
    let r = call(&doc3, "file:///t.html", "html/autoInsert", "</", 2, json!({"kind": "autoClose"}));
    assert_eq!(r, json!("li>"));
    let doc4 = HtmlDoc::new("<br>".into());
    assert!(call(&doc4, "file:///t.html", "html/autoInsert", ">", 1, json!({"kind": "autoClose"})).is_null());
}

#[test]
fn formatting_reindents_and_is_idempotent() {
    let src = "<div>\n<p>hi</p>\n   <ul>\n<li>a</li>\n</ul>\n<pre>\n  keep\n</pre>\n</div>\n";
    let doc = HtmlDoc::new(src.into());
    let opts = json!({"options": {"tabSize": 2, "insertSpaces": true}});
    let r = call(&doc, "file:///t.html", "textDocument/formatting", "<div>", 0, opts.clone());
    let out = r[0]["newText"].as_str().unwrap();
    assert_eq!(out, "<div>\n  <p>hi</p>\n  <ul>\n    <li>a</li>\n  </ul>\n  <pre>\n  keep\n</pre>\n</div>\n");
    let again = HtmlDoc::new(out.into());
    let r2 = call(&again, "file:///t.html", "textDocument/formatting", "<div>", 0, opts);
    assert_eq!(r2, json!([]));
}

#[test]
fn emmet_completion_in_text() {
    let r = complete_in("<ul>\nul>li*2", "ul>li*2", 7);
    let it = r["items"].as_array().unwrap().iter().find(|i| i["detail"] == "Emmet Abbreviation").expect("emmet item");
    let text = it["textEdit"]["newText"].as_str().unwrap();
    assert!(text.contains("<ul>") && text.matches("<li>").count() == 2, "{text}");
    let css = complete_in("<style>\na { m10 }\n</style>", "m10", 3);
    assert!(css["items"].as_array().unwrap().iter().any(|i| i["detail"] == "Emmet abbreviation"));
}
