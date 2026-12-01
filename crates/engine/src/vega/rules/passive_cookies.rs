//! Cookie attribute checks (`Set-Cookie` parsing plus Secure/HttpOnly/scope rules).

use super::text::scheme_host;
use super::{uri_path, Finding, FnRule, ResponseRule};
use crate::vega::model::{HttpRequest, HttpResponse};

pub fn register(v: &mut Vec<Box<dyn ResponseRule>>) {
    v.push(Box::new(FnRule {
        id: "vinfo-cookie",
        name: "Cookie Security Module",
        f: cookie_flags,
    }));
    v.push(Box::new(FnRule {
        id: "vinfo-cookie-scope",
        name: "Cookie Scope Detection",
        f: cookie_scope,
    }));
}

struct Cookie {
    header: String,
    name: String,
    domain: Option<String>,
    path: String,
    secure: bool,
}

fn parse_cookies(res: &HttpResponse) -> Vec<Cookie> {
    res.headers
        .iter()
        .filter(|(k, _)| k.eq_ignore_ascii_case("set-cookie"))
        .map(|(_, raw)| {
            let mut parts = raw.split(';');
            let name = parts
                .next()
                .unwrap_or("")
                .split('=')
                .next()
                .unwrap_or("")
                .trim()
                .to_string();
            let mut c = Cookie {
                header: raw.clone(),
                name,
                domain: None,
                path: String::new(),
                secure: false,
            };
            for attr in parts {
                let (k, v) = attr.split_once('=').unwrap_or((attr, ""));
                match k.trim().to_ascii_lowercase().as_str() {
                    "secure" => c.secure = true,
                    "domain" => c.domain = Some(v.trim().to_string()),
                    "path" => c.path = v.trim().to_string(),
                    _ => {}
                }
            }
            c
        })
        .collect()
}

const SESSION_MARKERS: [&str; 17] = [
    "ASP.NET_SessionId",
    "ASPSESSIONID",
    "sessionid",
    "_session",
    "JSESSIONID",
    "PHPSESSID",
    "symfony",
    "PD-H-SESSION-ID",
    "PD-S-SESSION-ID",
    "SITESERVER",
    "cfid",
    "cftoken",
    "jsessionid",
    "sessid",
    "sid",
    "viewstate",
    "zenid",
];

fn cookie_flags(req: &HttpRequest, res: &HttpResponse, out: &mut Vec<Finding>) {
    let p = uri_path(&req.uri);
    let (scheme, host) = scheme_host(&req.uri);
    let ssl = scheme == "https";
    let http_only = re!(r"(?i);\s*HttpOnly;*");
    for c in parse_cookies(res) {
        let mk = |t: &str| {
            let key = format!("{t}:{host}{}{}", c.name, c.path);
            Finding::new(t, &p, key, c.header.clone())
        };
        let session_hits = SESSION_MARKERS
            .iter()
            .filter(|m| c.header.contains(**m))
            .count();
        if !c.secure {
            (0..session_hits).for_each(|_| out.push(mk("vinfo-sessioncookie-secure")));
            if ssl && session_hits == 0 {
                out.push(mk("vinfo-cookie-secure"));
            }
        }
        if !http_only.is_match(&c.header) {
            (0..session_hits).for_each(|_| out.push(mk("vinfo-sessioncookie-httponly")));
            if session_hits == 0 {
                out.push(mk("vinfo-cookie-httponly"));
            }
        }
        if c.secure && !ssl {
            out.push(mk("vinfo-securecookie-insecurechannel"));
        }
    }
}

fn too_liberal(host: &str, domain: &str) -> bool {
    if domain == host {
        return false;
    }
    let (h, d): (Vec<&str>, Vec<&str>) = (host.split('.').collect(), domain.split('.').collect());
    d.len() < h.len() || (d.len() == h.len() && d[0].is_empty())
}

fn cookie_scope(req: &HttpRequest, res: &HttpResponse, out: &mut Vec<Finding>) {
    let (_, host) = scheme_host(&req.uri);
    if re!(r"^[0-9]{1,3}\.[0-9]{1,3}\.[0-9]{1,3}\.[0-9]{1,3}$").is_match(&host) {
        return;
    }
    let p = uri_path(&req.uri);
    for c in parse_cookies(res) {
        let Some(domain) = c.domain.as_deref().filter(|d| !d.is_empty()) else {
            continue;
        };
        if too_liberal(&host, domain) {
            let key = format!("vinfo-cookie-scope{host}{}{domain}{}", c.name, c.path);
            out.push(Finding::new(
                "vinfo-cookie-scope",
                &p,
                key,
                c.header.clone(),
            ));
        }
    }
}
