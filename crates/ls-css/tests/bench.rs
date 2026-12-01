//! 1 MB parse + diagnose benchmark. Run:
//! `cargo test --release --test bench -- --nocapture`

use ls_css::diag::diagnostics;
use ls_css::doc::Doc;
use ls_css::scan::Lang;
use std::time::Instant;

fn big_css(target: usize, dirty: bool) -> String {
    let (webkit, bogus) = if dirty { ("-webkit-transition: all .1s;", "bogus-prop: 1;") } else { ("transition: all .1s;", "gap: 1px;") };
    let mut s = String::with_capacity(target + 512);
    let mut i = 0;
    while s.len() < target {
        s.push_str(&format!(
            ".c{i} > .item-{i}:hover, #id{i} a::before {{\n  color: #3366{:02x};\n  margin: {}px auto;\n  display: flex;\n  \
             {webkit}\n  {bogus}\n  background: rgba(0, 0, 0, .5) url(img/{i}.png);\n}}\n\
             @media (min-width: {}px) {{ .c{i} {{ padding: 0 {}em }} }}\n",
            i % 256, i % 40, 300 + i % 900, i % 5
        ));
        i += 1;
    }
    s
}

fn run(label: &str, dirty: bool) {
    let text = big_css(1_000_000, dirty);
    let bytes = text.len();
    let t = Instant::now();
    let doc = Doc::new(text, Lang::Css);
    let parse = t.elapsed();
    let t = Instant::now();
    let diags = diagnostics(&doc);
    let diag = t.elapsed();
    println!("BENCH css/{label} {bytes} bytes: scan {parse:?}, diagnose {diag:?} ({} diagnostics)", diags.len());
    assert!(parse.as_secs() < 5 && diag.as_secs() < 10);
}

#[test]
fn one_megabyte_css() {
    run("clean", false);
    run("dirty", true);
}
