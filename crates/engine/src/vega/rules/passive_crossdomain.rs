//! Flash/Silverlight `crossdomain.xml` policy audit.

use super::text::elements;
use super::{uri_path, Finding, FnRule, ResponseRule};
use crate::vega::model::{HttpRequest, HttpResponse};

pub fn register(v: &mut Vec<Box<dyn ResponseRule>>) {
    v.push(Box::new(FnRule {
        id: "vinfo-crossdomain",
        name: "Insecure Cross-Domain Policy",
        f: crossdomain,
    }));
}

fn crossdomain(req: &HttpRequest, res: &HttpResponse, out: &mut Vec<Finding>) {
    let p = uri_path(&req.uri);
    if !p.contains("crossdomain.xml") {
        return;
    }
    let tld = re!(r"^\*.[0-9A-Za-z_]{2,6}$");
    let mut raise = |kind: &str| {
        let key = format!("vinfo-crossdomain-{kind}{p}");
        out.push(Finding::new(
            &format!("vinfo-crossdomain-{kind}"),
            &p,
            key,
            res.body.clone(),
        ));
    };
    let body = &res.body;
    for t in elements(body, "site-control") {
        if t.attr("permitted-cross-domain-policies") == Some("all") {
            raise("sc-policies-all");
        }
    }
    for t in elements(body, "allow-access-from") {
        let d = t.attr("domain").unwrap_or("null");
        if d == "*" {
            raise("aafd-domain-wildcard");
        }
        if tld.is_match(d) {
            raise("aafd-domain-wildcardtld");
        }
        if t.attr("secure") == Some("false") {
            raise("aafd-secure-false");
        }
    }
    for t in elements(body, "allow-http-request-headers-from") {
        let d = t.attr("domain").unwrap_or("null");
        if d == "*" {
            raise("ahrf-domain-wildcard");
        }
        if tld.is_match(d) {
            raise("ahrf-domain-wildcardtld");
        }
        if t.attr("headers") == Some("*") {
            raise("ahrf-headers-wildcard");
        }
        if t.attr("secure") == Some("false") {
            raise("ahrf-secure-false");
        }
    }
}
