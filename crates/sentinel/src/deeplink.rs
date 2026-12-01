//! Deep-link analyzer — port of FBH `deeplink_analyzer.py`: Android manifest intent
//! filters + handler source checks, and iOS `CFBundleURLSchemes` / open-URL handlers.
//!
//! Deliberate fixes over the Python: `<data>` elements of one filter are combined
//! (scheme and host are usually split across elements), the dangerous-scheme test uses
//! bare scheme names (the Python looked for `file://` inside a scheme that never has
//! `://`), and "dangerous use" follows one level of local-variable assignment.

use crate::scan_common::{for_each_text_file, xml_attrs as attrs, Severity};
use regex::Regex;
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

const DANGEROUS_SCHEMES: &[&str] = &["file", "content", "intent", "javascript", "data"];
const DANGEROUS_CONTEXTS: &[&str] = &[
    "loadUrl",
    "loadData",
    "startActivity",
    "sendBroadcast",
    "Runtime.exec",
    "ProcessBuilder",
    "openFileOutput",
    "openFileInput",
];
const VALIDATORS: &[&str] = &[".startsWith(", ".contains(", ".matches(", ".equals("];
/// Cap on scheme × host combinations per intent filter.
const MAX_COMBOS: usize = 64;

#[derive(Debug, Clone, Serialize)]
pub struct DeepLinkParam {
    pub name: String,
    pub kind: &'static str,
    pub validated: bool,
    pub validation_method: Option<String>,
    pub is_dangerous: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct DeepLink {
    pub scheme: String,
    pub host: String,
    pub path_pattern: String,
    pub activity: String,
    pub is_browsable: bool,
    pub is_exported: bool,
    pub parameters: Vec<DeepLinkParam>,
    pub handler_method: Option<String>,
    pub risk: Severity,
    pub vulnerabilities: Vec<String>,
    pub poc_url: String,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct DeepLinkSummary {
    pub total: usize,
    pub browsable: usize,
    pub exported: usize,
    pub critical: usize,
    pub high: usize,
    pub medium: usize,
    pub vulnerable: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct IosHandler {
    pub file: String,
    pub validated: bool,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct DeepLinkReport {
    pub links: Vec<DeepLink>,
    pub ios_handlers: Vec<IosHandler>,
    pub summary: DeepLinkSummary,
}

fn re(p: &str) -> Regex {
    Regex::new(p).expect("static deeplink regex")
}

/// Extract deep links (VIEW / scheme-bearing intent filters) from a manifest.
pub fn parse_manifest(xml: &str) -> Vec<DeepLink> {
    let pkg = attrs(xml.split('>').next().unwrap_or(""))
        .get("package")
        .cloned();
    let act_re =
        re(r"(?s)<(?:activity|activity-alias)\b([^>]*?)(?:/>|>(.*?)</activity(?:-alias)?>)");
    let filt_re = re(r"(?s)<intent-filter\b[^>]*>(.*?)</intent-filter>");
    let tag = |t: &str| re(&format!(r"<{t}\b([^>]*?)/?>"));
    let (action_re, cat_re, data_re) = (tag("action"), tag("category"), tag("data"));
    let mut out = Vec::new();
    for act in act_re.captures_iter(xml) {
        let a = attrs(&act[1]);
        let raw = a
            .get("targetActivity")
            .or(a.get("name"))
            .cloned()
            .unwrap_or_default();
        let activity = match (&pkg, raw.starts_with('.')) {
            (Some(p), true) => format!("{p}{raw}"),
            _ => raw,
        };
        let exported = a.get("exported").is_some_and(|v| v == "true");
        for f in filt_re.captures_iter(act.get(2).map_or("", |m| m.as_str())) {
            let body = &f[1];
            let names = |r: &Regex| -> Vec<String> {
                r.captures_iter(body)
                    .filter_map(|c| attrs(&c[1]).remove("name"))
                    .collect()
            };
            let view = names(&action_re)
                .iter()
                .any(|n| n == "android.intent.action.VIEW");
            let browsable = names(&cat_re)
                .iter()
                .any(|n| n == "android.intent.category.BROWSABLE");
            let (mut schemes, mut hosts, mut path) = (vec![], vec![], String::new());
            for d in data_re.captures_iter(body) {
                let d = attrs(&d[1]);
                schemes.extend(d.get("scheme").cloned());
                hosts.extend(d.get("host").cloned());
                if path.is_empty() {
                    path = d
                        .get("pathPattern")
                        .or(d.get("pathPrefix"))
                        .or(d.get("path"))
                        .cloned()
                        .unwrap_or_default();
                }
            }
            if schemes.is_empty() && !(view && !hosts.is_empty()) {
                continue;
            }
            if schemes.is_empty() {
                schemes.push("http".into());
            }
            if hosts.is_empty() {
                hosts.push(String::new());
            }
            for (s, h) in schemes
                .iter()
                .flat_map(|s| hosts.iter().map(move |h| (s, h)))
                .take(MAX_COMBOS)
            {
                out.push(DeepLink {
                    scheme: s.clone(),
                    host: h.clone(),
                    path_pattern: path.clone(),
                    activity: activity.clone(),
                    is_browsable: browsable,
                    is_exported: exported || browsable,
                    parameters: vec![],
                    handler_method: None,
                    risk: if browsable {
                        Severity::High
                    } else if exported {
                        Severity::Medium
                    } else {
                        Severity::Low
                    },
                    vulnerabilities: vec![],
                    poc_url: String::new(),
                });
            }
        }
    }
    out
}

fn tainted_vars(src: &str, param: &str) -> Vec<String> {
    let r = re(&format!(
        r#"(\w+)\s*=\s*[^;]*"{}"\s*\)"#,
        regex::escape(param)
    ));
    r.captures_iter(src).map(|c| c[1].to_string()).collect()
}

/// Statements (split on `;`) that mention `param` directly or through a tainted local.
fn statements_using<'a>(src: &'a str, param: &str) -> Vec<&'a str> {
    let lit = format!("\"{param}\"");
    let vars = tainted_vars(src, param);
    let var_re = (!vars.is_empty()).then(|| {
        let alt: Vec<_> = vars.iter().map(|v| regex::escape(v)).collect();
        re(&format!(r"\b(?:{})\b", alt.join("|")))
    });
    src.split(';')
        .filter(|s| s.contains(&lit) || var_re.as_ref().is_some_and(|r| r.is_match(s)))
        .collect()
}

/// Fill `parameters`, `handler_method` and validation state from handler source.
pub fn analyze_handler(link: &mut DeepLink, src: &str) {
    if !src.contains("getIntent()") {
        return;
    }
    let pats: [(&str, &'static str); 4] = [
        (r#"getStringExtra\s*\(\s*"(\w+)"\s*\)"#, "string"),
        (r#"getIntExtra\s*\(\s*"(\w+)""#, "int"),
        (r#"getBooleanExtra\s*\(\s*"(\w+)""#, "boolean"),
        (r#"getQueryParameter\s*\(\s*"(\w+)"\s*\)"#, "string"),
    ];
    for (p, kind) in pats {
        for c in re(p).captures_iter(src) {
            if link.parameters.iter().any(|x| x.name == c[1]) {
                continue;
            }
            let uses = statements_using(src, &c[1]);
            let method = VALIDATORS
                .iter()
                .find(|v| uses.iter().any(|s| s.contains(**v)));
            link.parameters.push(DeepLinkParam {
                name: c[1].to_string(),
                kind,
                validated: method.is_some(),
                validation_method: method.map(|m| m.trim_matches(&['.', '('][..]).to_string()),
                is_dangerous: uses
                    .iter()
                    .any(|s| DANGEROUS_CONTEXTS.iter().any(|d| s.contains(d))),
            });
        }
    }
    link.handler_method = re(r"(?:private|protected|public)\s+void\s+(\w+)\s*\([^)]*Intent")
        .captures(src)
        .map(|c| c[1].to_string());
}

/// Apply the Python's vulnerability rules and risk escalation.
pub fn detect_vulnerabilities(link: &mut DeepLink) {
    let mut v = Vec::new();
    if link.is_browsable {
        v.push("Externally triggerable via browser/email/SMS".to_string());
    }
    for p in link
        .parameters
        .iter()
        .filter(|p| p.is_dangerous && !p.validated)
    {
        v.push(format!(
            "Unvalidated parameter '{}' used in dangerous context",
            p.name
        ));
        link.risk = Severity::Critical;
    }
    let scheme = link.scheme.to_lowercase();
    if let Some(d) = DANGEROUS_SCHEMES
        .iter()
        .find(|d| scheme.trim_end_matches(':') == **d)
    {
        v.push(format!("Dangerous URL scheme: {d}"));
        link.risk = link.risk.max(Severity::High);
    }
    if link.host.is_empty() && link.is_browsable {
        v.push("No host restriction - accepts any domain".into());
        link.risk = link.risk.max(Severity::High);
    }
    link.vulnerabilities = v;
}

/// Test URL for a link, with `attacker.example` payloads in dangerous parameters.
pub fn poc_url(link: &DeepLink) -> String {
    let host = if link.host.is_empty() {
        "example.com"
    } else {
        &link.host
    };
    let path = if link.path_pattern.is_empty() {
        "/"
    } else {
        &link.path_pattern
    };
    let mut url = format!("{}://{host}{path}", link.scheme);
    let q: Vec<String> = link
        .parameters
        .iter()
        .map(|p| {
            let v = match (p.is_dangerous, p.name.to_lowercase().contains("url")) {
                (true, true) => "https://attacker.example/poc.html",
                (true, false) => "PAYLOAD",
                _ => "test",
            };
            format!("{}={v}", p.name)
        })
        .collect();
    if !q.is_empty() {
        url.push('?');
        url.push_str(&q.join("&"));
    }
    url
}

fn find_source(sources: &Path, activity: &str) -> Option<PathBuf> {
    let rel = activity.replace('.', "/");
    for ext in ["java", "kt"] {
        let p = sources.join(format!("{rel}.{ext}"));
        if p.is_file() {
            return Some(p);
        }
    }
    let class = activity.rsplit('.').next()?;
    WalkDir::new(sources)
        .into_iter()
        .filter_map(|e| e.ok())
        .find_map(|e| {
            let n = e.file_name().to_str()?;
            (n == format!("{class}.java") || n == format!("{class}.kt")).then(|| e.into_path())
        })
}

fn summarize(links: &[DeepLink]) -> DeepLinkSummary {
    let n = |r: Severity| links.iter().filter(|l| l.risk == r).count();
    DeepLinkSummary {
        total: links.len(),
        browsable: links.iter().filter(|l| l.is_browsable).count(),
        exported: links.iter().filter(|l| l.is_exported).count(),
        critical: n(Severity::Critical),
        high: n(Severity::High),
        medium: n(Severity::Medium),
        vulnerable: links
            .iter()
            .filter(|l| !l.vulnerabilities.is_empty())
            .count(),
    }
}

/// Analyze a decompiled Android tree (`AndroidManifest.xml` + optional `sources/`).
pub fn analyze_android(decompiled: &Path) -> DeepLinkReport {
    let manifest = core_kit::read_searchable_text(
        &decompiled.join("AndroidManifest.xml"),
        crate::scan_common::MAX_FILE_BYTES,
    );
    let mut links = manifest.map(|m| parse_manifest(&m)).unwrap_or_default();
    let sources = decompiled.join("sources");
    let mut cache: HashMap<String, Option<String>> = HashMap::new();
    for l in &mut links {
        let src = cache.entry(l.activity.clone()).or_insert_with(|| {
            let p = find_source(&sources, &l.activity)?;
            core_kit::read_searchable_text(&p, crate::scan_common::MAX_FILE_BYTES)
        });
        if let Some(src) = src {
            analyze_handler(l, src);
        }
        detect_vulnerabilities(l);
        l.poc_url = poc_url(l);
    }
    DeepLinkReport {
        summary: summarize(&links),
        links,
        ios_handlers: vec![],
    }
}

/// URL schemes declared in an XML `Info.plist` (`CFBundleURLSchemes`).
pub fn plist_url_schemes(plist: &str) -> Vec<String> {
    let arr = re(r"(?s)<key>CFBundleURLSchemes</key>\s*<array>(.*?)</array>");
    let s = re(r"<string>\s*([^<]*?)\s*</string>");
    arr.captures_iter(plist)
        .flat_map(|a| {
            s.captures_iter(&a[1])
                .map(|c| c[1].to_string())
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Whether source text defines an iOS open-URL handler, and if it checks the URL.
pub fn ios_handler_state(src: &str) -> Option<bool> {
    let handler = re(
        r"application:.*openURL:|application\(_.*open url|openURLContexts|onOpenURL|continue userActivity",
    );
    if !handler.is_match(src) {
        return None;
    }
    let check = re(
        r"\.host\b|\.scheme\b|\bhost\]|\bscheme\]|allowedHosts|whitelist|allowlist|URLComponents|NSURLComponents",
    );
    Some(check.is_match(src))
}

/// Analyze an extracted IPA tree: URL schemes from `Info.plist` plus handler checks.
pub fn analyze_ios(root: &Path) -> DeepLinkReport {
    let mut links = Vec::new();
    for_each_text_file(root, &["plist"], |file, text| {
        if !file.ends_with("Info.plist") {
            return;
        }
        for s in plist_url_schemes(text) {
            let mut l = DeepLink {
                scheme: s,
                host: String::new(),
                path_pattern: String::new(),
                activity: file.to_string(),
                is_browsable: true,
                is_exported: true,
                parameters: vec![],
                handler_method: None,
                risk: Severity::Medium,
                vulnerabilities: vec!["Custom URL scheme can be claimed by any app (no ownership verification); prefer Universal Links".into()],
                poc_url: String::new(),
            };
            if DANGEROUS_SCHEMES.contains(&l.scheme.to_lowercase().as_str()) {
                l.risk = Severity::High;
            }
            l.poc_url = format!("{}://", l.scheme);
            links.push(l);
        }
    });
    let mut handlers = Vec::new();
    for_each_text_file(root, &["m", "mm", "swift"], |file, text| {
        if let Some(validated) = ios_handler_state(text) {
            handlers.push(IosHandler {
                file: file.to_string(),
                validated,
            });
        }
    });
    DeepLinkReport {
        summary: summarize(&links),
        links,
        ios_handlers: handlers,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BROWSABLE: &str = r#"<action android:name="android.intent.action.VIEW"/>
   <category android:name="android.intent.category.BROWSABLE"/>"#;

    fn manifest() -> String {
        format!(
            r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="com.ex.app">
<application>
 <activity android:name=".WebActivity" android:exported="true">
  <intent-filter>{BROWSABLE}<data android:scheme="myapp"/></intent-filter>
  <intent-filter>{BROWSABLE}
   <data android:scheme="https"/><data android:host="ex.com" android:pathPrefix="/open"/>
  </intent-filter>
 </activity>
 <activity android:name="com.ex.app.Internal" android:exported="false"/>
 <activity android:name="com.ex.app.Pay" android:exported="true">
  <intent-filter><action android:name="android.intent.action.MAIN"/></intent-filter>
 </activity>
</application></manifest>"#
        )
    }

    const HANDLER_BAD: &str = r#"public class WebActivity { protected void onCreate(Intent i) {
 String u = getIntent().getData().getQueryParameter("url");
 webView.loadUrl(u);
 String id = getIntent().getStringExtra("id");
}}"#;

    const HANDLER_OK: &str = r#"public class WebActivity { void h(Intent i) {
 String u = getIntent().getStringExtra("url");
 if (u.startsWith("https://ex.com/")) { webView.loadUrl(u); }
}}"#;

    #[test]
    fn parses_manifest_and_merges_data_elements() {
        let links = parse_manifest(&manifest());
        assert_eq!(links.len(), 2, "{links:?}");
        assert_eq!(links[0].scheme, "myapp");
        assert_eq!(links[0].host, "");
        assert_eq!(links[0].activity, "com.ex.app.WebActivity");
        assert!(links[0].is_browsable && links[0].is_exported);
        // https + host come from separate <data> elements of one filter
        assert_eq!(
            (links[1].scheme.as_str(), links[1].host.as_str()),
            ("https", "ex.com")
        );
        assert_eq!(links[1].path_pattern, "/open");
    }

    #[test]
    fn flags_unvalidated_dangerous_parameter() {
        let mut l = parse_manifest(&manifest()).remove(0);
        analyze_handler(&mut l, HANDLER_BAD);
        detect_vulnerabilities(&mut l);
        let url = l.parameters.iter().find(|p| p.name == "url").unwrap();
        assert!(url.is_dangerous && !url.validated);
        assert!(
            !l.parameters
                .iter()
                .find(|p| p.name == "id")
                .unwrap()
                .is_dangerous
        );
        assert_eq!(l.risk, Severity::Critical);
        assert_eq!(l.handler_method.as_deref(), Some("onCreate"));
        assert!(l
            .vulnerabilities
            .iter()
            .any(|v| v.contains("Unvalidated parameter 'url'")));
        assert!(l
            .vulnerabilities
            .iter()
            .any(|v| v.contains("No host restriction")));
        assert_eq!(
            poc_url(&l),
            "myapp://example.com/?id=test&url=https://attacker.example/poc.html"
        );
    }

    #[test]
    fn validated_parameter_is_not_critical() {
        let mut l = parse_manifest(&manifest()).remove(1);
        analyze_handler(&mut l, HANDLER_OK);
        detect_vulnerabilities(&mut l);
        assert!(l.parameters[0].validated);
        assert_eq!(
            l.parameters[0].validation_method.as_deref(),
            Some("startsWith")
        );
        assert_eq!(l.risk, Severity::High); // browsable, but no critical flow
        assert_eq!(
            l.vulnerabilities,
            vec!["Externally triggerable via browser/email/SMS"]
        );
    }

    #[test]
    fn dangerous_scheme_detected_without_slashes() {
        let mut l = parse_manifest(&manifest()).remove(0);
        l.scheme = "javascript".into();
        detect_vulnerabilities(&mut l);
        assert!(l
            .vulnerabilities
            .iter()
            .any(|v| v == "Dangerous URL scheme: javascript"));
    }

    #[test]
    fn analyze_android_reads_manifest_and_sources() {
        let dir = std::env::temp_dir().join(format!("dl-{}", uuid::Uuid::new_v4()));
        let src = dir.join("sources/com/ex/app");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(dir.join("AndroidManifest.xml"), manifest()).unwrap();
        std::fs::write(src.join("WebActivity.java"), HANDLER_BAD).unwrap();
        let r = analyze_android(&dir);
        assert_eq!(r.summary.total, 2);
        assert_eq!(r.summary.browsable, 2);
        assert_eq!(r.summary.critical, 2);
        assert!(r.links[0].poc_url.starts_with("myapp://"));
        std::fs::remove_dir_all(&dir).ok();
    }

    const PLIST: &str = "<dict><key>CFBundleURLTypes</key><array><dict><key>CFBundleURLSchemes</key>\n<array><string>fbapp</string><string>fbapp-dev</string></array></dict></array></dict>";

    #[test]
    fn ios_schemes_and_handlers() {
        assert_eq!(plist_url_schemes(PLIST), vec!["fbapp", "fbapp-dev"]);
        let bad = "- (BOOL)application:(UIApplication*)a openURL:(NSURL*)u options:(id)o { [self go:u]; return YES; }";
        let good = "func application(_ app: UIApplication, open url: URL, options: [UIApplication.OpenURLOptionsKey: Any]) -> Bool { guard url.host == \"x\" else { return false }; return true }";
        assert_eq!(ios_handler_state(bad), Some(false));
        assert_eq!(ios_handler_state(good), Some(true));
        assert_eq!(ios_handler_state("int main(){}"), None);
    }

    #[test]
    fn analyze_ios_dir() {
        let dir = std::env::temp_dir().join(format!("dli-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("Payload/A.app")).unwrap();
        std::fs::write(dir.join("Payload/A.app/Info.plist"), PLIST).unwrap();
        std::fs::write(
            dir.join("Payload/A.app/AppDelegate.m"),
            "- (BOOL)application:(UIApplication*)a openURL:(NSURL*)u {}",
        )
        .unwrap();
        let r = analyze_ios(&dir);
        assert_eq!(r.summary.total, 2);
        assert_eq!(r.summary.medium, 2);
        assert_eq!(r.ios_handlers.len(), 1);
        assert!(!r.ios_handlers[0].validated);
        std::fs::remove_dir_all(&dir).ok();
    }
}
