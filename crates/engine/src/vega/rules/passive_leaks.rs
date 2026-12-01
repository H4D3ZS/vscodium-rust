//! Information-disclosure rules: internal IPs, e-mail addresses, filesystem
//! paths and server-side source code in responses.

use super::text::{delimited, scheme_host};
use super::{uri_path, Finding, FnRule, ResponseRule};
use crate::vega::model::{HttpRequest, HttpResponse};
use regex::Regex;

pub fn register(v: &mut Vec<Box<dyn ResponseRule>>) {
    let rules: [(
        &'static str,
        &'static str,
        fn(&HttpRequest, &HttpResponse, &mut Vec<Finding>),
    ); 4] = [
        ("vinfo-1918", "Internal IP Addresses", internal_ips),
        ("vinfo-emails", "E-Mail Finder", emails),
        ("vinfo-paths", "Path Disclosure", paths),
        ("vinfo-source", "Source Code Disclosure", source_code),
    ];
    for (id, name, f) in rules {
        v.push(Box::new(FnRule { id, name, f }));
    }
}

fn valid_ipv4(ip: &str) -> bool {
    let parts: Vec<&str> = ip.split('.').collect();
    parts.len() == 4
        && parts
            .iter()
            .all(|p| p.parse::<u16>().is_ok_and(|n| n <= 255))
}

fn internal_ips(req: &HttpRequest, res: &HttpResponse, out: &mut Vec<Finding>) {
    let find = re!(r"1(?:92|0|72)(?:\.[12]?[0-9]{1,2}){3}");
    let private =
        re!(r"^(?:127\.0\.0\.1|10\.|172\.1[6-9]\.|172\.2[0-9]\.|172\.3[0-1]\.|192\.168\.)");
    let (_, host) = scheme_host(&req.uri);
    let mut found: Vec<String> = Vec::new();
    for m in find.find_iter(&res.body) {
        let ip = m.as_str();
        if ip != host && valid_ipv4(ip) && private.is_match(ip) && !found.iter().any(|f| f == ip) {
            found.push(ip.to_string());
        }
    }
    if !found.is_empty() {
        let (p, o) = (uri_path(&req.uri), found.join(" "));
        out.push(Finding::new(
            "vinfo-1918",
            &p,
            format!("vinfo-1918{p}{o}"),
            o,
        ));
    }
}

fn emails(req: &HttpRequest, res: &HttpResponse, out: &mut Vec<Finding>) {
    let at_domain = re!(r"@(?:[^\s.]{1,64}\.)+\S{2,6}");
    let loose = re!(r"[A-Za-z0-9_][^\s@]*@(?:[^\s.]{1,64}\.)+\S{2,6}");
    let strict = re!(
        r"(?i)[A-Za-z0-9_!#$%&'*+\-./=?^`{|}~]+@(?:(?:[a-z0-9][a-z0-9\-]{0,62}[a-z0-9]|[a-z])\.)+(?:aero|arpa|biz|com|coop|edu|gov|info|int|mil|museum|name|net|org|pro|travel|mobi|[a-z][a-z])"
    );
    if !at_domain.is_match(&res.body) {
        return;
    }
    let mut found: Vec<String> = Vec::new();
    for m in loose.find_iter(&res.body) {
        if let Some(s) = strict.find(m.as_str()) {
            let lower = s.as_str().to_lowercase();
            if !found.contains(&lower) {
                found.push(lower);
            }
        }
    }
    if !found.is_empty() {
        found.sort();
        let (p, o) = (uri_path(&req.uri), found.join(" "));
        out.push(Finding::new(
            "vinfo-emails",
            &p,
            format!("vinfo-emails{p}{o}"),
            o,
        ));
    }
}

const PATHS: [&str; 34] = [
    "/bin/",
    "/boot/",
    "/cdrom/",
    "/dev/",
    "/etc/",
    "/home/",
    "/initrd/",
    "/lib/",
    "/media/",
    "/mnt/",
    "/opt/",
    "/proc/",
    "/root/",
    "/sbin/",
    "/sys/",
    "/srv/",
    "/tmp/",
    "/usr/",
    "/var/",
    "/htdocs/",
    "/apache/",
    "C:\\",
    "D:\\",
    "E:\\",
    "Z:\\",
    "C:\\windows",
    "C:\\winnt\\",
    "C:\\win32\\",
    "C:\\win\\system\\",
    "C:\\windows\\system\\",
    "C:\\win32\\system\\",
    "C:\\winnt\\system\\",
    "C:\\Program Files\\",
    "C:\\Documents and Settings\\",
];

fn paths(req: &HttpRequest, res: &HttpResponse, out: &mut Vec<Finding>) {
    let hits: Vec<&str> = PATHS
        .iter()
        .copied()
        .filter(|p| res.body.contains(p))
        .collect();
    if hits.is_empty() {
        return;
    }
    let mut found: Vec<String> = Vec::new();
    for h in hits {
        let Ok(re) = Regex::new(&format!(r"(?i)({}[A-Z._\-\\/+~]*)", regex::escape(h))) else {
            continue;
        };
        if let Some(m) = re.find(&res.body) {
            if !found.iter().any(|f| f == m.as_str()) {
                found.push(m.as_str().to_string());
            }
        }
    }
    let (p, o) = (uri_path(&req.uri), found.join(" "));
    out.push(Finding::new(
        "vinfo-paths",
        &p,
        format!("vinfo-paths{o}"),
        o,
    ));
}

/// First match of each pattern, skipping XML prolog look-alikes.
fn source_hits(body: &str, regexes: &[&Regex], delim: (&str, &str)) -> String {
    let xml = re!(r"(?i)<?\s*xml");
    let mut out = String::new();
    let mut take = |m: Option<String>| {
        if let Some(t) = m.filter(|t| !xml.is_match(t)) {
            out.push_str(&t);
        }
    };
    regexes
        .iter()
        .for_each(|r| take(r.find(body).map(|m| m.as_str().to_string())));
    take(delimited(body, delim.0, delim.1));
    out
}

fn source_code(req: &HttpRequest, res: &HttpResponse, out: &mut Vec<Finding>) {
    let b = &res.body;
    let asp = source_hits(b, &[re!(r"(?s)<!--\s*%.+%\s*(?:--)?>")], ("<%", "%>"));
    let php = source_hits(b, &[re!(r"(?s)<!--\s*\?.+\?\s*(?:--)?>")], ("<?", "?>"));
    let jsp1 = re!(r"<jsp:.+\s+(?:[^/]|/+[^/>])+/*/>");
    let jsp2 = re!(r"<jsp:.+>:!</jsp:(?s:.)</jsp:[^>]*>");
    let jsp = {
        let xml = re!(r"(?i)<?\s*xml");
        [jsp1, jsp2]
            .iter()
            .filter_map(|r| r.find(b).map(|m| m.as_str().to_string()))
            .filter(|t| !xml.is_match(t))
            .collect::<String>()
    };
    let mut output = String::new();
    for (kind, found) in [("ASP or JSP", asp), ("PHP", php), ("JSP Tag", jsp)] {
        if !found.is_empty() {
            output.push_str(&format!("Possible {kind} code: \n{found}"));
        }
    }
    if !output.is_empty() {
        let p = uri_path(&req.uri);
        out.push(Finding::new(
            "vinfo-source",
            &p,
            format!("vinfo-source:{p}"),
            output,
        ));
    }
}
