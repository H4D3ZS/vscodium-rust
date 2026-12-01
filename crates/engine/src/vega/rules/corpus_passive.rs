//! Synthetic passive-module corpus (recorder input; removed with the JS runtime).

use crate::vega::model::{HttpRequest, HttpResponse};
use crate::vega::rules::fixture::{JsOut, PassiveCase};

type H<'a> = &'a [(&'a str, &'a str)];

fn case(m: &str, n: &str, uri: &str, status: u16, h: H, body: &str, intended: Option<&[&str]>) -> PassiveCase {
    PassiveCase {
        module: m.into(),
        name: n.into(),
        request: HttpRequest { uri: uri.into(), ..Default::default() },
        response: HttpResponse {
            status,
            headers: h.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(),
            body: body.into(),
            ..Default::default()
        },
        intended: intended.map(|v| v.iter().map(|s| s.to_string()).collect()),
        js: JsOut::default(),
    }
}

pub fn passive() -> Vec<PassiveCase> {
    let mut v = Vec::new();
    let mut a = |m: &str, n: &str, uri: &str, st: u16, h: H, body: &str, i: Option<&[&str]>| {
        v.push(case(m, n, uri, st, h, body, i));
    };
    let x = "http://t.example.org/";
    let hx = "https://www.example.com/";
    // insecure-script-include
    let m = "insecure-script-include";
    a(m, "xs+insecure", hx, 200, &[], r#"<script src="http://cdn.tracker.net/a.js"></script>"#, Some(&["xs-script-include", "insecure-script-include"]));
    a(m, "protocol-relative", hx, 200, &[], r#"<script src="//cdn.tracker.net/a.js"></script>"#, None);
    a(m, "xs-https", "http://www.example.com/", 200, &[], r#"<script src="https://cdn.tracker.net/a.js"></script>"#, Some(&["xs-script-include"]));
    a(m, "same-domain", "http://www.example.com/", 200, &[], r#"<script src="https://static.example.com/a.js"></script>"#, None);
    // vauthhttp
    let m = "vauthhttp";
    a(m, "no-action", x, 200, &[], r#"<form method="post"><input type="password" name="p"></form>"#, Some(&["vauthhttp"]));
    a(m, "https-action", x, 200, &[], r#"<form action="https://t.example.org/l"><input type="password"></form>"#, None);
    a(m, "https-page-http-action", hx, 200, &[], r#"<form action="http://t.example.org/l"><input type="password"></form>"#, Some(&["vauthhttp"]));
    a(m, "no-password", x, 200, &[], r#"<form><input type="text"></form>"#, None);
    // vautocomplete
    let m = "vautocomplete";
    a(m, "pos", x, 200, &[], r#"<form><input type="password" name="p"></form>"#, Some(&["vautocomplete"]));
    a(m, "off", x, 200, &[], r#"<form><input type="password" autocomplete="off"></form>"#, None);
    a(m, "outside-form", x, 200, &[], r#"<input type="password">"#, None);
    // vdirlist
    let m = "vdirlist";
    let dir = "<h1>Index of /files</h1><a>Name</a> Size <a>Parent Directory</a>";
    a(m, "pos", "http://t.example.org/files/", 200, &[], dir, None);
    a(m, "neg", x, 200, &[], "welcome", None);
    a(m, "sorted-listing", "http://t.example.org/files/?C=N;O=D", 200, &[], dir, None);
    a(m, "one-pattern", x, 200, &[], "Index of things", None);
    // vfileupload
    let m = "vfileupload";
    a(m, "pos", x, 200, &[], r#"<form><input type="file" name="f"></form>"#, Some(&["vfileupload"]));
    a(m, "neg", x, 200, &[], r#"<form><input type="text"></form>"#, None);
    // vhttpauth
    let m = "vhttpauth";
    a(m, "http-401", x, 401, &[], "denied", Some(&["vhttpauth"]));
    a(m, "https-401", hx, 401, &[], "denied", None);
    a(m, "http-200", x, 200, &[], "ok", None);
    // vinfo-1918
    let m = "vinfo-1918";
    a(m, "internal", x, 200, &[], "host 192.168.1.5 and 10.0.0.12", Some(&["vinfo-1918"]));
    a(m, "public", x, 200, &[], "ip 8.8.8.8", None);
    a(m, "version", x, 200, &[], "version 1.2.3.4", None);
    // vinfo-ajax
    let m = "vinfo-ajax";
    a(m, "pos", x, 200, &[], "<script>var r = new XMLHttpRequest();</script>", Some(&["vinfo-ajax"]));
    a(m, "neg", x, 200, &[], "<script>var a = 1;</script>", None);
    // vinfo-blank
    let m = "vinfo-blank";
    a(m, "empty-200", x, 200, &[], "", Some(&["vinfo-blank"]));
    a(m, "empty-204", x, 204, &[], "", Some(&[]));
    a(m, "empty-redirect", x, 302, &[("Location", "/b")], "", Some(&[]));
    a(m, "body", x, 200, &[], "x", None);
    // vinfo-comments
    let m = "vinfo-comments";
    a(m, "pos", x, 200, &[], "<html><!-- TODO: remove admin backdoor --></html>", None);
    a(m, "plain", x, 200, &[], "<!-- plain -->", None);
    a(m, "login", x, 200, &[], "<!-- login form below -->", None);
    // vinfo-cookie-scope
    let m = "vinfo-cookie-scope";
    let w = "http://www.example.com/";
    a(m, "liberal", w, 200, &[("Set-Cookie", "a=b; Domain=.example.com; Path=/")], "x", Some(&["vinfo-cookie-scope"]));
    a(m, "exact", w, 200, &[("Set-Cookie", "a=b; Domain=www.example.com")], "x", Some(&[]));
    a(m, "nodomain", w, 200, &[("Set-Cookie", "a=b")], "x", Some(&[]));
    // vinfo-cookie
    let m = "vinfo-cookie";
    a(m, "http-session", "http://t.example.org/a?q=1", 200, &[("Set-Cookie", "PHPSESSID=abc; path=/")], "x", Some(&["vinfo-sessioncookie-secure", "vinfo-sessioncookie-httponly"]));
    a(m, "https-ok", "https://t.example.org/", 200, &[("Set-Cookie", "foo=bar; Secure; HttpOnly")], "x", Some(&[]));
    a(m, "https-plain", "https://t.example.org/", 200, &[("Set-Cookie", "foo=bar")], "x", Some(&["vinfo-cookie-secure", "vinfo-cookie-httponly"]));
    a(m, "secure-on-http", x, 200, &[("Set-Cookie", "x=1; Secure; HttpOnly")], "x", Some(&["vinfo-securecookie-insecurechannel"]));
    // vinfo-crossdomain
    let m = "vinfo-crossdomain";
    let cd = r#"<cross-domain-policy><site-control permitted-cross-domain-policies="all"/><allow-access-from domain="*" secure="false"/><allow-http-request-headers-from domain="*.com" headers="*"/></cross-domain-policy>"#;
    a(m, "pos", "http://t.example.org/crossdomain.xml", 200, &[], cd, Some(&["vinfo-crossdomain-sc-policies-all", "vinfo-crossdomain-aafd-domain-wildcard", "vinfo-crossdomain-aafd-secure-false", "vinfo-crossdomain-ahrf-domain-wildcardtld", "vinfo-crossdomain-ahrf-headers-wildcard"]));
    a(m, "other-path", "http://t.example.org/other.xml", 200, &[], cd, None);
    a(m, "safe", "http://t.example.org/crossdomain.xml", 200, &[], r#"<cross-domain-policy><allow-access-from domain="example.com"/></cross-domain-policy>"#, None);
    // vinfo-emails
    let m = "vinfo-emails";
    a(m, "two", x, 200, &[], "contact: Admin@Example.com, sales@example.org", None);
    a(m, "none", x, 200, &[], "no emails here", None);
    a(m, "dupes", x, 200, &[], "a@x.com A@X.com", None);
    // vinfo-errorpages
    let m = "vinfo-errorpages";
    a(m, "php", x, 200, &[], "<b>Warning</b>: foo() in <b>/var/www/x.php</b> on line <b>12</b>", None);
    a(m, "tomcat-500", x, 500, &[], "<title>Apache Tomcat/7.0 - Error Report</title>", Some(&["vinfo-errorpages-java"]));
    a(m, "java-exception", x, 500, &[], "java.lang.Exception: boom", None);
    a(m, "403", x, 403, &[], "<TITLE>403 Forbidden</TITLE>", None);
    a(m, "403-as-200", x, 200, &[], "<TITLE>403 Forbidden</TITLE>", None);
    a(m, "clean", x, 200, &[], "all good", None);
    // vinfo-feeds
    let m = "vinfo-feeds";
    a(m, "rss", x, 200, &[], r#"<link rel="alternate" type="application/rss+xml" href="/f">"#, None);
    a(m, "atom", x, 200, &[], r#"<link rel="alternate" type="application/atom+xml" href="/f">"#, None);
    a(m, "opml", x, 200, &[], r#"<opml version="1.0">"#, None);
    a(m, "none", x, 200, &[], "<p>hi</p>", None);
    // vinfo-headers
    let m = "vinfo-headers";
    a(m, "xss0", x, 200, &[("X-XSS-Protection", "0")], "x", Some(&["vinfo-xss-filter-disabled"]));
    a(m, "cors", x, 200, &[("Access-Control-Allow-Origin", "*")], "x", Some(&["vinfo-insecure-cors-ac"]));
    a(m, "cors-ok", x, 200, &[("Access-Control-Allow-Origin", "https://a.com")], "x", None);
    a(m, "both", x, 200, &[("X-XSS-Protection", "0"), ("Access-Control-Allow-Origin", "*")], "x", Some(&["vinfo-xss-filter-disabled", "vinfo-insecure-cors-ac"]));
    // vinfo-metatags
    let m = "vinfo-metatags";
    a(m, "generator", x, 200, &[], r#"<meta name="generator" content="Microsoft FrontPage 4.0">"#, None);
    a(m, "charset", x, 200, &[], r#"<meta charset="utf-8">"#, None);
    a(m, "author", x, 200, &[], r#"<meta name="author" content="Bob"><meta name="viewport" content="user-scalable=no">"#, None);
    // vinfo-missing-charset
    let m = "vinfo-missing-charset";
    a(m, "pos", "http://t.example.org/p?a=1", 200, &[("Content-Type", "text/html")], "<p>x</p>", None);
    a(m, "header-charset", x, 200, &[("Content-Type", "text/html; charset=utf-8")], "<p>x</p>", None);
    a(m, "css", x, 200, &[("Content-Type", "text/css")], "a{}", None);
    a(m, "meta", x, 200, &[("Content-Type", "text/html")], "<meta charset=utf-8>", None);
    a(m, "empty", x, 200, &[("Content-Type", "text/html")], "", None);
    // vinfo-oracle
    let m = "vinfo-oracle";
    a(m, "pos", x, 200, &[], "<!-- Created by Oracle HTTP Server -->", Some(&["vinfo-oracle"]));
    a(m, "neg", x, 200, &[], "hello", None);
    // vinfo-paths
    let m = "vinfo-paths";
    a(m, "linux", x, 200, &[], "error in /var/www/html/index.php on line 3", None);
    a(m, "windows", x, 200, &[], r"file C:\Program Files\App\x.dll missing", None);
    a(m, "none", x, 200, &[], "nothing", None);
    // vinfo-source
    let m = "vinfo-source";
    a(m, "php", x, 200, &[], "<html><?php echo $x; ?></html>", None);
    a(m, "xml", x, 200, &[], r#"<?xml version="1.0"?><a/>"#, None);
    a(m, "asp", x, 200, &[], "<% Response.Write(x) %>", None);
    a(m, "clean", x, 200, &[], "<p>ok</p>", None);
    // vinfo-unsafe-charset
    let m = "vinfo-unsafe-charset";
    a(m, "header", x, 200, &[("Content-Type", "text/html; charset=utf-16")], "<p>x</p>", None);
    a(m, "safe", x, 200, &[("Content-Type", "text/html; charset=utf-8")], "<p>x</p>", None);
    a(m, "body", x, 200, &[("Content-Type", "text/html")], r#"<meta http-equiv="Content-Type" content="text/html; charset=shift_jis">"#, None);
    // vinfo-wsdl
    let m = "vinfo-wsdl";
    a(m, "pos", x, 200, &[], "<wsdl:definitions/>", None);
    a(m, "neg", x, 200, &[], "<a/>", None);
    // vinfo-xframeoptions
    let m = "vinfo-xframeoptions";
    a(m, "missing", x, 200, &[], "<p>x</p>", Some(&["vinfo-xframeoptions"]));
    a(m, "deny", x, 200, &[("X-Frame-Options", "DENY")], "<p>x</p>", Some(&[]));
    a(m, "bogus", x, 200, &[("X-Frame-Options", "bogus")], "<p>x</p>", Some(&["vinfo-xframeoptions"]));
    a(m, "empty", x, 200, &[], "", Some(&[]));
    // vpii-cc
    let m = "vpii-cc";
    a(m, "valid", x, 200, &[], "card 4111 1111 1111 1111 ok", None);
    a(m, "invalid", x, 200, &[], "card 4111 1111 1111 1112", None);
    a(m, "dashed", x, 200, &[], "5500-0000-0000-0004", None);
    // vpii-ssnsin
    let m = "vpii-ssnsin";
    a(m, "ssn", x, 200, &[], "SSN 123-45-6789 on file", Some(&["vpii-ssnsin-ssn"]));
    a(m, "sin", x, 200, &[], "SIN 046 454 286", Some(&["vpii-ssnsin-sin"]));
    a(m, "none", x, 200, &[], "nothing", None);
    // vvcs-users
    let m = "vvcs-users";
    a(m, "pos", x, 200, &[], "$Id: file.c,v 1.2 2020/01/02 10:11:12 bob Exp $", None);
    a(m, "neg", x, 200, &[], "plain", None);
    // ssrf-probe
    let m = "ssrf-probe";
    a(m, "passwd", "http://t.example.org/?u=x", 200, &[], "root:x:0:0:root:/root", None);
    a(m, "two", x, 200, &[], "169.254.169.254 and instance-id", None);
    a(m, "none", x, 200, &[], "fine", None);
    v
}
