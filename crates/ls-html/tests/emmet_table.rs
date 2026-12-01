//! Table-driven Emmet tests (HTML and CSS).
use ls_html::emmet::{expand_html, extract_abbreviation, Options};

fn plain() -> Options {
    Options { snippet_stops: false, ..Options::default() }
}

#[test]
fn html_table() {
    let cases: &[(&str, &str)] = &[
        ("div", "<div></div>"),
        ("p", "<p></p>"),
        (".a", "<div class=\"a\"></div>"),
        ("#x", "<div id=\"x\"></div>"),
        ("p#x.a.b", "<p id=\"x\" class=\"a b\"></p>"),
        ("p.a#x", "<p class=\"a\" id=\"x\"></p>"),
        ("p.a.b.c", "<p class=\"a b c\"></p>"),
        ("p{hi}", "<p>hi</p>"),
        ("p{hello world}", "<p>hello world</p>"),
        ("{x}", "x"),
        ("a", "<a href=\"\"></a>"),
        ("a[href=#]", "<a href=\"#\"></a>"),
        ("a[href=\"x y\" title=t]", "<a href=\"x y\" title=\"t\"></a>"),
        ("a:link", "<a href=\"http://\"></a>"),
        ("a:mail", "<a href=\"mailto:\"></a>"),
        ("a.x", "<a href=\"\" class=\"x\"></a>"),
        ("a{click}", "<a href=\"\">click</a>"),
        ("input[disabled.]", "<input type=\"text\" disabled>"),
        ("div[data-x='1' hidden.]", "<div data-x=\"1\" hidden></div>"),
        ("img", "<img src=\"\" alt=\"\">"),
        ("br", "<br>"),
        ("hr", "<hr>"),
        ("link", "<link rel=\"stylesheet\" href=\"\">"),
        ("link:css", "<link rel=\"stylesheet\" href=\"style.css\">"),
        ("link:favicon", "<link rel=\"shortcut icon\" type=\"image/x-icon\" href=\"favicon.ico\">"),
        ("script:src", "<script src=\"\"></script>"),
        ("meta:vp", "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1.0\">"),
        ("input:t", "<input type=\"text\" name=\"\" id=\"\">"),
        ("input:c", "<input type=\"checkbox\" name=\"\" id=\"\">"),
        ("input:r", "<input type=\"radio\" name=\"\" id=\"\">"),
        ("input:s", "<input type=\"submit\" value=\"\">"),
        ("input:b", "<input type=\"button\" value=\"\">"),
        ("input:email", "<input type=\"email\" name=\"\" id=\"\">"),
        ("btn", "<button></button>"),
        ("btn:s", "<button type=\"submit\"></button>"),
        ("form:post", "<form action=\"\" method=\"post\"></form>"),
        ("form:get", "<form action=\"\" method=\"get\"></form>"),
        ("bq", "<blockquote></blockquote>"),
        ("fig", "<figure></figure>"),
        ("figc", "<figcaption></figcaption>"),
        ("cap", "<caption></caption>"),
        ("colg", "<colgroup></colgroup>"),
        ("fst", "<fieldset></fieldset>"),
        ("ifr", "<iframe src=\"\" frameborder=\"0\"></iframe>"),
        ("emb", "<embed src=\"\" type=\"\">"),
        ("obj", "<object data=\"\" type=\"\"></object>"),
        ("div>p", "<div>\n  <p></p>\n</div>"),
        ("div>p>span", "<div>\n  <p><span></span></p>\n</div>"),
        ("div+p", "<div></div>\n<p></p>"),
        ("div>p+p", "<div>\n  <p></p>\n  <p></p>\n</div>"),
        ("div>p>span+em^b", "<div>\n  <p><span></span><em></em></p>\n  <b></b>\n</div>"),
        ("div>p>span^^h1", "<div>\n  <p><span></span></p>\n</div>\n<h1></h1>"),
        ("span+span", "<span></span><span></span>"),
        ("li*2", "<li></li>\n<li></li>"),
        ("ul>li*3", "<ul>\n  <li></li>\n  <li></li>\n  <li></li>\n</ul>"),
        ("ul>.a", "<ul>\n  <li class=\"a\"></li>\n</ul>"),
        ("ol>.a", "<ol>\n  <li class=\"a\"></li>\n</ol>"),
        ("table>.r>.c", "<table>\n  <tr class=\"r\">\n    <td class=\"c\"></td>\n  </tr>\n</table>"),
        ("select>.o", "<select name=\"\" id=\"\">\n  <option class=\"o\"></option>\n</select>"),
        ("p>.x", "<p><span class=\"x\"></span></p>"),
        ("em>.x", "<em><span class=\"x\"></span></em>"),
        ("li>a", "<li><a href=\"\"></a></li>"),
        ("ul>li>a{x}", "<ul>\n  <li><a href=\"\">x</a></li>\n</ul>"),
        ("(div>p)*2", "<div>\n  <p></p>\n</div>\n<div>\n  <p></p>\n</div>"),
        ("div>(p+span)*2", "<div>\n  <p></p>\n  <span></span>\n  <p></p>\n  <span></span>\n</div>"),
        ("(p+p)+h1", "<p></p>\n<p></p>\n<h1></h1>"),
        ("li.item$*3", "<li class=\"item1\"></li>\n<li class=\"item2\"></li>\n<li class=\"item3\"></li>"),
        ("p{n$$}*2", "<p>n01</p>\n<p>n02</p>"),
        ("p{n$@-}*3", "<p>n3</p>\n<p>n2</p>\n<p>n1</p>"),
        ("p{n$@3}*3", "<p>n3</p>\n<p>n4</p>\n<p>n5</p>"),
        ("p{n$@-3}*3", "<p>n5</p>\n<p>n4</p>\n<p>n3</p>"),
        ("ul>li*2>a{$}", "<ul>\n  <li><a href=\"\">1</a></li>\n  <li><a href=\"\">2</a></li>\n</ul>"),
        ("h$*2", "<h1></h1>\n<h2></h2>"),
        ("div>{a}+{b}", "<div>ab</div>"),
        ("div>{a}+p", "<div>\n  a\n  <p></p>\n</div>"),
        ("tb+", "<table>\n  <tr>\n    <td></td>\n  </tr>\n</table>"),
        ("ol+", "<ol>\n  <li></li>\n</ol>"),
        ("ul+", "<ul>\n  <li></li>\n</ul>"),
        ("ul+>li*2", "<ul>\n  <li></li>\n  <li></li>\n  <li></li>\n</ul>"),
        ("lorem3", "Lorem ipsum dolor."),
        ("p>lorem2", "<p>Lorem ipsum.</p>"),
        ("p*2>lorem1", "<p>Lorem.</p>\n<p>Lorem.</p>"),
        ("h1{a$}+h2{b$}", "<h1>a1</h1>\n<h2>b1</h2>"),
        ("DIV", "<DIV></DIV>"),
        ("my-el", "<my-el></my-el>"),
        ("p{a{b}c}", "<p>a{b}c</p>"),
        ("p{a\\}b}", "<p>a}b</p>"),
    ];
    let mut bad = Vec::new();
    for (abbr, want) in cases {
        match expand_html(abbr, &plain()) {
            Ok(got) if got == *want => {}
            other => bad.push(format!("{abbr:?}: want {want:?}, got {other:?}")),
        }
    }
    assert!(cases.len() >= 60);
    assert!(bad.is_empty(), "{} failures:\n{}", bad.len(), bad.join("\n"));
}

#[test]
fn html_snippet_stops() {
    let o = Options::default();
    let cases: &[(&str, &str)] = &[
        ("div", "<div>${1}</div>$0"),
        ("p{hi}", "<p>hi</p>$0"),
        ("a", "<a href=\"${1}\">${2}</a>$0"),
        ("ul>li*2", "<ul>\n  <li>${1}</li>\n  <li>${2}</li>\n</ul>$0"),
        ("br", "<br>$0"),
        ("p{cost \\$5}", "<p>cost \\$5</p>$0"),
    ];
    for (abbr, want) in cases {
        assert_eq!(expand_html(abbr, &o).as_deref(), Ok(*want), "{abbr}");
    }
    let sc = Options { self_closing: true, snippet_stops: false, ..Options::default() };
    assert_eq!(expand_html("br", &sc).unwrap(), "<br />");
    assert_eq!(expand_html("img", &sc).unwrap(), "<img src=\"\" alt=\"\" />");
    let tab = Options { indent: "\t".into(), snippet_stops: false, ..Options::default() };
    assert_eq!(expand_html("ul>li", &tab).unwrap(), "<ul>\n\t<li></li>\n</ul>");
}

#[test]
fn html_doctype_and_limits() {
    let doc = expand_html("!", &plain()).unwrap();
    assert!(doc.starts_with("<!DOCTYPE html>\n<html lang=\"en\">"), "{doc}");
    assert!(doc.contains("<meta charset=\"UTF-8\">"));
    assert!(doc.contains("<title>Document</title>"));
    assert!(doc.contains("name=\"viewport\""));
    assert!(doc.ends_with("</html>"));
    assert_eq!(doc, expand_html("html:5", &plain()).unwrap());
    assert!(expand_html("doc", &plain()).unwrap().starts_with("<html>"));
    assert!(expand_html(&"a".repeat(2001), &plain()).is_err());
    assert!(expand_html("div*501", &plain()).is_err());
    assert!(expand_html("div*0", &plain()).is_err());
    assert!(expand_html("div*500>div*500", &plain()).is_err());
    assert!(expand_html(&format!("{}div{}", "(".repeat(70), ")".repeat(70)), &plain()).is_err());
    assert!(expand_html(&"a>".repeat(70), &plain()).is_err());
    assert!(expand_html("", &plain()).is_err());
    assert!(expand_html("div>", &plain()).is_err());
    assert!(expand_html("div[a", &plain()).is_err());
    assert!(expand_html("p{x", &plain()).is_err());
    assert!(expand_html("(a", &plain()).is_err());
    assert!(expand_html("a)", &plain()).is_err());
    assert!(expand_html("div>div*500", &plain()).is_ok());
}

#[test]
fn html_extract() {
    let cases: &[(&str, Option<(usize, &str)>)] = &[
        ("ul>li", Some((0, "ul>li"))),
        ("  ul>li*3", Some((2, "ul>li*3"))),
        ("foo a[href=\"x y\"]", Some((4, "a[href=\"x y\"]"))),
        ("say p{hello world}", Some((4, "p{hello world}"))),
        ("<div>ul>li", Some((5, "ul>li"))),
        ("<div class=\"a\"> p.x", Some((16, "p.x"))),
        ("<div cl", None),
        ("", None),
        ("   ", None),
        ("x}", None),
        ("(a+b)*2", Some((0, "(a+b)*2"))),
        ("a b", Some((2, "b"))),
        ("10", None),
        ("a;b", Some((2, "b"))),
    ];
    for (line, want) in cases {
        assert_eq!(extract_abbreviation(line), *want, "{line:?}");
    }
}
