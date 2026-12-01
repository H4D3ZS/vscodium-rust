//! Passive form checks: cleartext passwords, password autocomplete, file upload.

use super::text::{elements, forms, is_https};
use super::{uri_path, Finding, FnRule, ResponseRule};
use crate::vega::model::{HttpRequest, HttpResponse};

pub fn register(v: &mut Vec<Box<dyn ResponseRule>>) {
    v.push(Box::new(FnRule {
        id: "vauthhttp",
        name: "Cleartext Password Over HTTP",
        f: auth_http,
    }));
    v.push(Box::new(FnRule {
        id: "vautocomplete",
        name: "Form autocomplete",
        f: autocomplete,
    }));
    v.push(Box::new(FnRule {
        id: "vfileupload",
        name: "File Upload Detection",
        f: file_upload,
    }));
}

fn auth_http(req: &HttpRequest, res: &HttpResponse, out: &mut Vec<Finding>) {
    let https = is_https(req);
    let p = uri_path(&req.uri);
    for form in forms(&res.body) {
        let action = form.attr("action").map(str::to_lowercase);
        let insecure = match &action {
            None => !https,
            Some(a) => (!a.starts_with("https") && !https) || (a.contains("http:") && https),
        };
        if !insecure {
            continue;
        }
        let name = form.attr("name").unwrap_or("").to_string();
        for input in elements(&form.inner, "input")
            .iter()
            .filter(|i| i.attr("type") == Some("password"))
        {
            let _ = input;
            out.push(Finding::new(
                "vauthhttp",
                &p,
                format!("vauthhttp:{p}:{name}"),
                String::new(),
            ));
        }
    }
}

fn autocomplete(req: &HttpRequest, res: &HttpResponse, out: &mut Vec<Finding>) {
    let found = forms(&res.body)
        .iter()
        .flat_map(|f| elements(&f.inner, "input"))
        .filter(|i| i.attr("type") == Some("password"))
        .filter(|i| i.attr("autocomplete").map(str::to_lowercase).as_deref() != Some("off"))
        .count();
    if found > 0 {
        let p = uri_path(&req.uri);
        out.push(Finding::new(
            "vautocomplete",
            &p,
            format!("vautocomplete:{p}"),
            String::new(),
        ));
    }
}

fn file_upload(req: &HttpRequest, res: &HttpResponse, out: &mut Vec<Finding>) {
    let any = elements(&res.body, "input").iter().any(|i| {
        i.attr("type")
            .is_some_and(|t| t.eq_ignore_ascii_case("file"))
    });
    if any {
        let p = uri_path(&req.uri);
        out.push(Finding::new(
            "vfileupload",
            &p,
            format!("vfileupload{p}"),
            String::new(),
        ));
    }
}
