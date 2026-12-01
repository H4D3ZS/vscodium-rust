//! Synthetic injection-module scenarios (recorder input; removed with the JS runtime).

use crate::vega::model::{FuzzableParam, HttpResponse, ParamLocation, PathState};
use crate::vega::rules::fixture::{InjCase, JsOut, ServerRule};

fn ps(uri: &str, params: &[(&str, &str)], post: bool) -> PathState {
    PathState {
        uri: uri.into(),
        is_post_target: post,
        params: params
            .iter()
            .map(|(n, v)| FuzzableParam {
                name: n.to_string(),
                value: v.to_string(),
                location: if post { ParamLocation::Post } else { ParamLocation::Query },
            })
            .collect(),
        fuzz_index: if params.is_empty() { None } else { Some(0) },
        fingerprint: None,
    }
}

fn res(status: u16, h: &[(&str, &str)], body: &str, ms: u64) -> HttpResponse {
    HttpResponse {
        status,
        headers: h.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(),
        body: body.into(),
        elapsed_ms: ms,
        ..Default::default()
    }
}

fn rule(when: &[&str], r: HttpResponse) -> ServerRule {
    ServerRule { when: when.iter().map(|s| s.to_string()).collect(), res: r }
}

const PAGE: &str = "<html><ul><li>alice</li><li>bob</li><li>carol</li></ul></html>";

struct B(Vec<InjCase>);

impl B {
    fn add(&mut self, m: &str, n: &str, p: PathState, rules: Vec<ServerRule>, intended: Option<&[&str]>) {
        self.0.push(InjCase {
            module: m.into(),
            name: n.into(),
            ps: p,
            baseline: res(200, &[], PAGE, 10),
            rules,
            default: res(200, &[], PAGE, 10),
            intended: intended.map(|v| v.iter().map(|s| s.to_string()).collect()),
            js: JsOut::default(),
        });
    }
}

pub fn injection() -> Vec<InjCase> {
    let mut b = B(Vec::new());
    let q = || ps("http://t.example.org/item?id=1", &[("id", "1")], false);
    let word = || ps("http://t.example.org/item?id=abc", &[("id", "abc")], false);
    let err = res(500, &[], "You have an error in your SQL syntax", 10);
    let none = res(200, &[], "no results", 10);
    let slow = res(200, &[], PAGE, 31000);
    // bash-inject (Rhino-style header probes)
    let m = "bash-inject";
    let vuln = res(200, &[], "VEGA123 vulnerable VEGA123", 10);
    b.add(m, "echo", q(), vec![rule(&["User-Agent: () { :; }"], vuln)], None);
    b.add(m, "timing", q(), vec![rule(&["sleep 31"], slow.clone())], None);
    b.add(m, "clean", q(), vec![], None);
    // code-injection
    let m = "code-injection";
    let php = ps("http://t.example.org/index.php", &[("id", "1")], true);
    let phpq = ps("http://t.example.org/index.php?id=1", &[("id", "1")], false);
    b.add(m, "phpinfo", php.clone(), vec![rule(&["phpinfo"], res(200, &[], r#"<h1 class="p">PHP Version 7.4.3</h1>"#, 10))], None);
    b.add(m, "clean", php.clone(), vec![], Some(&[]));
    b.add(m, "echo", php, vec![rule(&["str_repeat"], res(200, &[], "vegavegavegavegavega", 10))], Some(&["vinfo-code-inject"]));
    b.add(m, "not-php", q(), vec![], None);
    b.add(m, "php-with-query", phpq, vec![], None);
    // command-injection
    let m = "command-injection";
    b.add(m, "unix", q(), vec![rule(&["sleep 31"], slow.clone())], None);
    b.add(m, "windows", q(), vec![rule(&["ping.exe"], slow.clone())], None);
    b.add(m, "clean", q(), vec![], None);
    // cross-domain-policy-audit (JS submits an invalid request and errors out)
    let m = "cross-domain-policy-audit";
    b.add(m, "root", ps("http://t.example.org/", &[], false), vec![], Some(&[]));
    b.add(m, "parametric", q(), vec![], None);
    // format-string-inject
    let m = "format-string-inject";
    b.add(m, "differs", q(), vec![rule(&["%nd"], none.clone())], Some(&["vinfo-format-string"]));
    b.add(m, "same", q(), vec![], None);
    // header-inject
    let m = "header-inject";
    let hdr = res(200, &[("Vega-Inject", "bogus")], PAGE, 10);
    b.add(m, "reflected", q(), vec![rule(&["Vega-Inject:bogus"], hdr)], Some(&["vinfo-header-inject"]));
    b.add(m, "clean", q(), vec![], None);
    // http-trace
    let m = "http-trace";
    let root = || ps("http://t.example.org/app/", &[], false);
    let tr = res(200, &[("Server", "Apache")], "TRACE /app/ HTTP/1.1\r\nSQUEEM1SH: OSS1FR4GE", 10);
    b.add(m, "vulnerable", root(), vec![rule(&["TRACE"], tr)], None);
    b.add(m, "refused", root(), vec![rule(&["TRACE"], res(405, &[], "no", 10))], None);
    b.add(m, "parametric", q(), vec![], None);
    // integer-overflow-inject
    let m = "integer-overflow-inject";
    b.add(m, "differs", q(), vec![rule(&["id=-2147483649"], err.clone())], Some(&["vinfo-integer-overflow"]));
    b.add(m, "same", q(), vec![], None);
    // local-file-include
    let m = "local-file-include";
    let lfi = |s: &str| res(200, &[], s, 10);
    b.add(m, "passwd", q(), vec![rule(&["etc/passwd"], lfi("root:x:0:0:root:/root:/bin/bash"))], None);
    b.add(m, "boot.ini", q(), vec![rule(&["boot.ini"], lfi("[boot loader]"))], None);
    b.add(m, "web.xml", q(), vec![rule(&["WEB-INF"], lfi("<web-app>"))], None);
    b.add(m, "path-fingerprint", q(), vec![rule(&["id=/./"], none.clone())], None);
    b.add(m, "clean", q(), vec![], None);
    // remote-file-include (JS handler is never invoked)
    let m = "remote-file-include";
    let gh = res(200, &[], "Google is built by a large team of engineers, designers, researchers, robots", 10);
    b.add(m, "included", q(), vec![rule(&["google.com/humans.txt"], gh)], Some(&["vinfo-rfi"]));
    b.add(m, "clean", q(), vec![], None);
    // shell-injection
    let m = "shell-injection";
    b.add(m, "uname", q(), vec![rule(&["uname"], res(200, &[], "Linux", 10))], Some(&["vinfo-shell-inject", "vinfo-shell-inject", "vinfo-shell-inject"]));
    b.add(m, "same", q(), vec![], None);
    // sql-arithmetic-inject
    let m = "sql-arithmetic-inject";
    b.add(m, "numeric", q(), vec![rule(&["id=1-0-9"], none.clone())], None);
    b.add(m, "numeric-clean", q(), vec![], None);
    b.add(m, "numeric-post", ps("http://t.example.org/login", &[("id", "1"), ("x", "y")], true), vec![rule(&["id=1-0-9"], none.clone())], None);
    b.add(m, "text", word(), vec![rule(&["id=9-1"], none.clone())], Some(&["vinfo-sql-inject"]));
    // sql-text-injection
    let m = "sql-text-injection";
    b.add(m, "boolean", q(), vec![rule(&["AND 1=2"], none.clone())], None);
    b.add(m, "quote-error", q(), vec![rule(&["id=1'\""], err.clone())], None);
    b.add(m, "clean", q(), vec![], None);
    // sql-timing-injection (JS never reaches the probes)
    let m = "sql-timing-injection";
    b.add(m, "sleep", q(), vec![rule(&["SLEEP(30)"], slow)], Some(&["vinfo-sql-inject"]));
    b.add(m, "clean", q(), vec![], Some(&[]));
    // url-injection
    let m = "url-injection";
    let loc = res(302, &[("Location", "http://vega.invalid/;?")], "", 10);
    b.add(m, "location", q(), vec![rule(&["vega.invalid"], loc)], Some(&["vinfo-url-inject"]));
    b.add(m, "reflected-tag", q(), vec![rule(&["vega.invalid"], res(200, &[], "x vega-xss-1 y", 10))], None);
    b.add(m, "clean", q(), vec![], None);
    // xml-injection
    let m = "xml-injection";
    b.add(m, "differs", q(), vec![rule(&["</vega><vega>"], err.clone())], Some(&["vinfo-xml-inject"]));
    b.add(m, "same", q(), vec![], None);
    // xpath-injection
    let m = "xpath-injection";
    b.add(m, "xpath2", q(), vec![rule(&["1 eq 1"], none.clone())], None);
    b.add(m, "xpath1", q(), vec![rule(&["true()"], none)], None);
    b.add(m, "clean", q(), vec![], None);
    // xss-injection
    let m = "xss-injection";
    b.add(m, "reflect", q(), vec![rule(&["vega-xss-3-"], res(200, &[], "<p>vega-xss-3-</textarea></p>", 10))], None);
    b.add(m, "clean", q(), vec![], None);
    b.0
}
