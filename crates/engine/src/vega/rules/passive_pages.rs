//! Passive rules keyed on status codes and body content: directory listings,
//! blank pages, error pages, feeds, WSDL, version-control strings, SSRF markers.

use super::text::is_https;
use super::{uri_path, Finding, FnRule, ResponseRule};
use crate::vega::model::{HttpRequest, HttpResponse};
use regex::Regex;

pub fn register(v: &mut Vec<Box<dyn ResponseRule>>) {
    let rules: [(
        &'static str,
        &'static str,
        fn(&HttpRequest, &HttpResponse, &mut Vec<Finding>),
    ); 9] = [
        ("vdirlist", "Directory Listing Detection", dirlist),
        (
            "vhttpauth",
            "HTTP Authentication Over Unencrypted HTTP",
            http_auth,
        ),
        ("vinfo-blank", "Empty Response Body", blank),
        ("vinfo-wsdl", "WSDL Detector", wsdl),
        ("vvcs-users", "Version Control String Detection", vcs_string),
        (
            "vinfo-oracle",
            "Oracle Application Server Fingerprint",
            oracle,
        ),
        ("ssrf-probe", "SSRF / cloud metadata indicators", ssrf),
        ("vinfo-errorpages", "Error Page Detection", error_pages),
        ("vinfo-feeds", "RSS/Atom/OPML Feed Detector", feeds),
    ];
    for (id, name, f) in rules {
        v.push(Box::new(FnRule { id, name, f }));
    }
}

fn dirlist(req: &HttpRequest, res: &HttpResponse, out: &mut Vec<Finding>) {
    let pats = [
        re!(r"(?-u:\b)Index of(?-u:\b)"),
        re!(r"(?-u:\b)Name(?-u:\b)"),
        re!(r"(?-u:\b)Size(?-u:\b)"),
        re!(r"(?-u:\b)Parent Directory(?-u:\b)"),
        re!(r"(?-u:\b)Folder Listing(?-u:\b)"),
        re!(r"(?-u:\b)Directory Listing(?-u:\b)"),
    ];
    let hits = pats.iter().filter(|p| p.is_match(&res.body)).count();
    // Sorted-column index pages (`?C=N;O=D`) are skipped, as the original did.
    let sorted = req.uri.find("C=").is_some_and(|i| i > 0);
    if !sorted && hits >= 2 {
        let p = uri_path(&req.uri);
        out.push(Finding::new(
            "vdirlist",
            &p,
            format!("vdirlist:{p}"),
            res.body.clone(),
        ));
    }
}

fn http_auth(req: &HttpRequest, res: &HttpResponse, out: &mut Vec<Finding>) {
    if res.status == 401 && !is_https(req) {
        let p = uri_path(&req.uri);
        out.push(Finding::new(
            "vhttpauth",
            &p,
            format!("vhttpauth:{p}"),
            res.body.clone(),
        ));
    }
}

fn blank(req: &HttpRequest, res: &HttpResponse, out: &mut Vec<Finding>) {
    if !res.body.is_empty() || res.has_header("location") {
        return;
    }
    if ![401, 304, 404, 204].contains(&res.status) {
        let p = uri_path(&req.uri);
        out.push(Finding::new(
            "vinfo-blank",
            &p,
            format!("vinfo-blank:{p}"),
            String::new(),
        ));
    }
}

fn wsdl(req: &HttpRequest, res: &HttpResponse, out: &mut Vec<Finding>) {
    if res.body.contains("<wsdl:") {
        let p = uri_path(&req.uri);
        out.push(Finding::new(
            "vinfo-wsdl",
            &p,
            format!("vinfo-wsdl:{p}"),
            res.body.clone(),
        ));
    }
}

fn vcs_string(req: &HttpRequest, res: &HttpResponse, out: &mut Vec<Finding>) {
    let re = re!(
        r"\$.{1,12}: .*? .*? [0-9]{4}[-/][0-9]{1,2}[-/][0-9]{1,2} [0-9]{1,2}:[0-9]{1,2}:[0-9]{1,2}.* (.*?) (Exp )?\$"
    );
    if re.is_match(&res.body) {
        let p = uri_path(&req.uri);
        out.push(Finding::new(
            "vvcs-users",
            &p,
            format!("vvcs-users:{p}"),
            res.body.clone(),
        ));
    }
}

fn oracle(req: &HttpRequest, res: &HttpResponse, out: &mut Vec<Finding>) {
    if res.body.contains("<!-- Created by Oracle ") {
        let p = uri_path(&req.uri);
        out.push(Finding::new(
            "vinfo-oracle",
            &p,
            format!("vinfo-oracle:{p}"),
            "<!-- Created by Oracle..".into(),
        ));
    }
}

fn ssrf(req: &HttpRequest, res: &HttpResponse, out: &mut Vec<Finding>) {
    const MARKERS: [&str; 7] = [
        "169.254.169.254",
        "metadata.google",
        "100.100.100.200",
        "computeMetadata",
        "ami-id",
        "instance-id",
        "root:x:0:0",
    ];
    if res.fetch_fail {
        return;
    }
    for m in MARKERS.iter().filter(|m| res.body.contains(**m)) {
        let key = format!("modern-ssrf:{}:{m}", req.uri);
        let f = Finding::new("vinfo-ssrf-metadata-leak", &req.uri, key, (*m).into());
        out.push(f.detection("Cloud metadata / SSRF indicator in response"));
    }
}

/// `(alert suffix, regex, required status codes)`; patterns keep the original
/// JavaScript string semantics (`"\s"` in a JS string literal is a bare `s`).
const ERROR_PAGES: [(&str, &str, &[u16]); 15] = [
    ("java", "<title>s*Apache Tomcat.+Error Reports*</title>", &[500]),
    ("java", "java.lang.Exception", &[]),
    ("cf", "<title>s*Error Occurred While Processing Requests*</title>", &[]),
    ("php", "<b>Warning</b>: .+</b> on line <b>", &[]),
    ("php", "<b>Fatal error</b>: .+</b> on line <b>", &[]),
    ("asp", "<span><H1>Server Error in '/[/A-Za-z_0-9-]*' Application.<hr width=100% size=1 color=silver></H1>", &[]),
    ("asp", "<title>401 - Unauthorized: Access is denied due to invalid credentials.</title>", &[401]),
    ("asp", "System.UnauthorizedAccessException: Access to the path", &[]),
    ("django", r"t = loader.get_template.+# You need to create a \d{3}.html template.", &[]),
    ("django", "PythonHandler django.core.handlers.modpython", &[]),
    ("ruby", "<h1 class=\"error_title\">Ruby.+application could not be started</h1>", &[]),
    ("http", "<TITLE>500 Internal Server Error</TITLE>", &[500]),
    ("http", "<TITLE>401 Authorization Required</TITLE>", &[401]),
    ("http", "<h1>HTTP Status 401 - </h1>", &[401]),
    ("http", "<TITLE>403 Forbidden</TITLE>", &[403]),
];

fn error_pages(req: &HttpRequest, res: &HttpResponse, out: &mut Vec<Finding>) {
    let p = uri_path(&req.uri);
    // Like the original, once a status check passes it stays passed for later patterns.
    let mut code_ok = false;
    for (kind, pat, codes) in ERROR_PAGES {
        if codes.is_empty() || codes.contains(&res.status) {
            code_ok = true;
        }
        let Ok(re) = Regex::new(&format!("(?im){pat}")) else {
            continue;
        };
        if let Some(m) = re.find(&res.body).filter(|_| code_ok) {
            let key = format!("vinfo-errorpages{kind}{p}{}", m.as_str());
            out.push(Finding::new(
                &format!("vinfo-errorpages-{kind}"),
                &p,
                key,
                m.as_str().into(),
            ));
        }
    }
}

fn feeds(req: &HttpRequest, res: &HttpResponse, out: &mut Vec<Finding>) {
    let pats = [
        re!(r"(?i)<link.*rel=.*rss.*?>"),
        re!(r"(?i)<link.*rel=.*atom.*?>"),
        re!(r"(?i)<opml.*version.*?>"),
    ];
    let mut output = String::new();
    for re in pats {
        if let Some(m) = re.find(&res.body) {
            output.push_str(m.as_str());
            output.push('\n');
        }
    }
    if !output.is_empty() {
        let p = uri_path(&req.uri);
        out.push(Finding::new(
            "vinfo-feeds",
            &p,
            format!("vinfo-feeds{output}"),
            output,
        ));
    }
}
