//! 1 MB parse + diagnose benchmark. Run:
//! `cargo test --release --test bench -- --nocapture`

use ls_html::diag::diagnostics;
use ls_html::doc::HtmlDoc;
use std::time::Instant;

fn big_html(target: usize, dirty: bool) -> String {
    let mut s = String::from(
        "<!DOCTYPE html>\n<html>\n<head><title>x</title><style>.a { color: red; margin: 0 }</style></head>\n<body>\n",
    );
    let mut i = 0;
    while s.len() < target {
        let bad = if dirty && i % 7 == 0 { "<span>open" } else { "" };
        s.push_str(&format!(
            "<div id=\"d{i}\" class=\"row item-{i}\">\n  <ul><li><a href=\"/p/{i}.html\" target=\"_blank\">link {i}</a>\n  \
             <li><img src=\"i/{i}.png\" alt=\"\"></ul>\n  <p>Some &amp; text {i}</p>{bad}\n</div>\n",
        ));
        i += 1;
    }
    s.push_str("</body>\n</html>\n");
    s
}

fn run(label: &str, dirty: bool) {
    let text = big_html(1_000_000, dirty);
    let bytes = text.len();
    let t = Instant::now();
    let doc = HtmlDoc::new(text);
    let parse = t.elapsed();
    let t = Instant::now();
    let diags = diagnostics(&doc);
    let diag = t.elapsed();
    println!("BENCH html/{label} {bytes} bytes: parse {parse:?}, diagnose {diag:?} ({} diagnostics)", diags.len());
    assert!(parse.as_secs() < 5 && diag.as_secs() < 10);
}

#[test]
fn one_megabyte_html() {
    run("clean", false);
    run("dirty", true);
}
