//! Snippet table (name -> replacement abbreviation), element classes, lorem.

const VIEWPORT: &str = "meta[name=viewport content=\"width=device-width, initial-scale=1.0\"]";

/// Snippet name -> replacement abbreviation (parsed without snippet resolution).
const SNIPPETS: &[(&str, &str)] = &[
    ("!", "{<!DOCTYPE html>}+html[lang=en]>(head>meta[charset=UTF-8]+meta[name=viewport content=\"width=device-width, initial-scale=1.0\"]+title{Document})+body"),
    ("html:5", "{<!DOCTYPE html>}+html[lang=en]>(head>meta[charset=UTF-8]+meta[name=viewport content=\"width=device-width, initial-scale=1.0\"]+title{Document})+body"),
    ("doc", "html>(head>meta[charset=UTF-8]+title{Document})+body"),
    ("a", "a[href]"),
    ("a:link", "a[href=http://]"),
    ("a:mail", "a[href=mailto:]"),
    ("a:tel", "a[href=tel:+]"),
    ("abbr", "abbr[title]"),
    ("acr", "abbr[title]"),
    ("img", "img[src alt]"),
    ("link", "link[rel=stylesheet href]"),
    ("link:css", "link[rel=stylesheet href=style.css]"),
    ("link:favicon", "link[rel=\"shortcut icon\" type=image/x-icon href=favicon.ico]"),
    ("script:src", "script[src]"),
    ("meta:vp", VIEWPORT),
    ("meta:utf", "meta[http-equiv=Content-Type content=\"text/html;charset=UTF-8\"]"),
    ("base", "base[href]"),
    ("area", "area[shape coords href alt]"),
    ("map", "map[name]"),
    ("ifr", "iframe[src frameborder=0]"),
    ("iframe", "iframe[src frameborder=0]"),
    ("emb", "embed[src type]"),
    ("obj", "object[data type]"),
    ("param", "param[name value]"),
    ("src", "source[src type]"),
    ("trk", "track[src]"),
    ("audio:src", "audio[src]"),
    ("video:src", "video[src]"),
    ("btn", "button"),
    ("btn:s", "button[type=submit]"),
    ("btn:r", "button[type=reset]"),
    ("btn:b", "button[type=button]"),
    ("bq", "blockquote"),
    ("fig", "figure"),
    ("figc", "figcaption"),
    ("cap", "caption"),
    ("colg", "colgroup"),
    ("fst", "fieldset"),
    ("fset", "fieldset"),
    ("adr", "address"),
    ("str", "strong"),
    ("hdr", "header"),
    ("ftr", "footer"),
    ("sect", "section"),
    ("art", "article"),
    ("form", "form[action]"),
    ("form:get", "form[action method=get]"),
    ("form:post", "form[action method=post]"),
    ("label", "label[for]"),
    ("select", "select[name id]"),
    ("sel", "select[name id]"),
    ("opt", "option"),
    ("optg", "optgroup"),
    ("textarea", "textarea[name id cols=30 rows=10]"),
    ("tarea", "textarea[name id cols=30 rows=10]"),
    ("inp", "input[name id]"),
    ("input", "input[type=text]"),
    ("input:t", "input[type=text name id]"),
    ("input:text", "input[type=text name id]"),
    ("input:c", "input[type=checkbox name id]"),
    ("input:r", "input[type=radio name id]"),
    ("input:s", "input[type=submit value]"),
    ("input:b", "input[type=button value]"),
    ("input:email", "input[type=email name id]"),
    ("input:number", "input[type=number name id]"),
    ("input:p", "input[type=password name id]"),
    ("input:h", "input[type=hidden name]"),
    ("input:f", "input[type=file name id]"),
    ("ol+", "ol>li"),
    ("ul+", "ul>li"),
    ("dl+", "dl>dt+dd"),
    ("tb+", "table>tr>td"),
    ("table+", "table>tr>td"),
    ("sel+", "select>option"),
    ("tr+", "tr>td"),
];

pub fn lookup(name: &str) -> Option<&'static str> {
    SNIPPETS.iter().find(|(k, _)| *k == name).map(|(_, v)| *v)
}

const INLINE: &[&str] = &[
    "a", "abbr", "acronym", "applet", "b", "basefont", "bdo", "big", "br", "button", "cite", "code",
    "del", "dfn", "em", "font", "i", "iframe", "img", "input", "ins", "kbd", "label", "map", "object",
    "q", "s", "samp", "select", "small", "span", "strike", "strong", "sub", "sup", "textarea", "tt",
    "u", "var", "mark", "time", "wbr", "data", "output",
];

const VOID: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr",
];

pub fn is_inline(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    INLINE.contains(&n.as_str())
}

pub fn is_void(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    VOID.contains(&n.as_str())
}

/// Element name implied by the parent when the abbreviation gives none.
pub fn implicit_name(parent: &str) -> &'static str {
    let p = parent.to_ascii_lowercase();
    match p.as_str() {
        "ul" | "ol" | "menu" => "li",
        "table" | "tbody" | "thead" | "tfoot" => "tr",
        "tr" => "td",
        "select" | "optgroup" | "datalist" => "option",
        "colgroup" => "col",
        "p" => "span",
        _ if is_inline(&p) && !is_void(&p) => "span",
        _ => "div",
    }
}

const WORDS: &[&str] = &[
    "lorem", "ipsum", "dolor", "sit", "amet", "consectetur", "adipisicing", "elit", "sed", "do",
    "eiusmod", "tempor", "incididunt", "ut", "labore", "et", "dolore", "magna", "aliqua", "enim",
    "ad", "minim", "veniam", "quis", "nostrud", "exercitation", "ullamco", "laboris", "nisi",
    "aliquip", "ex", "ea", "commodo", "consequat", "duis", "aute", "irure", "in", "reprehenderit",
    "voluptate",
];

/// `lorem` / `lipsum` with an optional word count (default 30, max 1000).
pub fn lorem_count(name: &str) -> Option<usize> {
    let rest = name.strip_prefix("lorem").or_else(|| name.strip_prefix("lipsum"))?;
    if rest.is_empty() {
        return Some(30);
    }
    if rest.len() > 4 || !rest.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    rest.parse::<usize>().ok().filter(|n| *n > 0).map(|n| n.min(1000))
}

/// Deterministic placeholder text of `n` words.
pub fn lorem(n: usize) -> String {
    let words: Vec<&str> = (0..n).map(|i| WORDS[i % WORDS.len()]).collect();
    let mut s = words.join(" ");
    if let Some(f) = s.get_mut(0..1) {
        f.make_ascii_uppercase();
    }
    s.push('.');
    s
}
