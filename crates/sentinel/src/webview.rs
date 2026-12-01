//! WebView audit — port of FBH `static/webview_analyzer.py` (smali signatures) plus the
//! Java/Kotlin setting checks from `analyzers/webview_analyzer.py`.

use crate::scan_common::{clip, for_each_text_file, line_of, Severity};
use regex::Regex;
use serde::Serialize;
use std::path::Path;
use std::sync::OnceLock;

/// Stop collecting after this many findings.
pub const MAX_FINDINGS: usize = 2000;

struct Rule {
    id: &'static str,
    pattern: &'static str,
    title: &'static str,
    severity: Severity,
    description: &'static str,
    remediation: &'static str,
}

const SMALI_RULES: &[Rule] = &[
    Rule {
        id: "JS_BRIDGE_RCE",
        pattern: r"addJavascriptInterface\(Ljava/lang/Object;Ljava/lang/String;\)V",
        title: "Remote Code Execution (RCE) via JS Bridge",
        severity: Severity::Critical,
        description: "Exposing Java objects to WebView via addJavascriptInterface allows RCE on Android < 4.2 and potential logic bypasses on newer versions.",
        remediation: "Audit exposed methods and ensure they are annotated with @JavascriptInterface. Use safe communication channels like evaluateJavascript.",
    },
    Rule {
        id: "ALLOW_FILE_ACCESS",
        pattern: r"(?s)setAllowFileAccess\(Z\)V.*?const/4 v\d, 0x1",
        title: "Insecure WebView File Access",
        severity: Severity::High,
        description: "WebView is explicitly allowed to access files from the local filesystem (setAllowFileAccess(true)).",
        remediation: "Set setAllowFileAccess(false) unless explicitly required for a specific business use case.",
    },
    Rule {
        id: "UNIVERSAL_FILE_ACCESS",
        pattern: r"(?s)setAllowUniversalAccessFromFileURLs\(Z\)V.*?const/4 v\d, 0x1",
        title: "Insecure Universal File Access",
        severity: Severity::Critical,
        description: "WebView allows JavaScript from file URLs to access content from ANY origin, leading to total data exfiltration.",
        remediation: "Ensure setAllowUniversalAccessFromFileURLs(false) and setAllowFileAccessFromFileURLs(false).",
    },
    Rule {
        id: "INSECURE_SSL_ERROR",
        pattern: r"(?s)onReceivedSslError\(Landroid/webkit/WebView;Landroid/webkit/SslErrorHandler;Landroid/net/http/SslError;\)V.*?proceed\(\)V",
        title: "SSL Error Ignored in WebView",
        severity: Severity::High,
        description: "The application ignores SSL certificate errors (SslErrorHandler.proceed()), allowing for MITM attacks.",
        remediation: "Implement proper SSL validation. Do NOT call proceed() when an SSL error occurs.",
    },
];

const SOURCE_RULES: &[Rule] = &[
    Rule {
        id: "JS_BRIDGE_RCE",
        pattern: r"addJavascriptInterface\s*\(",
        title: "Remote Code Execution (RCE) via JS Bridge",
        severity: Severity::High,
        description: "A Java object is exposed to page JavaScript via addJavascriptInterface.",
        remediation: "Expose the minimum surface, annotate methods with @JavascriptInterface and only load trusted origins.",
    },
    Rule {
        id: "ALLOW_FILE_ACCESS",
        pattern: r"setAllowFileAccess\s*\(\s*true\s*\)",
        title: "Insecure WebView File Access",
        severity: Severity::High,
        description: "WebView is explicitly allowed to access the local filesystem.",
        remediation: "Set setAllowFileAccess(false) unless required.",
    },
    Rule {
        id: "FILE_URL_ACCESS",
        pattern: r"setAllowFileAccessFromFileURLs\s*\(\s*true\s*\)",
        title: "File URLs may read other file URLs",
        severity: Severity::High,
        description: "JavaScript loaded from a file URL can read other local files.",
        remediation: "Set setAllowFileAccessFromFileURLs(false).",
    },
    Rule {
        id: "UNIVERSAL_FILE_ACCESS",
        pattern: r"setAllowUniversalAccessFromFileURLs\s*\(\s*true\s*\)",
        title: "Insecure Universal File Access",
        severity: Severity::Critical,
        description: "JavaScript from file URLs can access content from any origin.",
        remediation: "Set setAllowUniversalAccessFromFileURLs(false).",
    },
    Rule {
        id: "JS_ENABLED",
        pattern: r"setJavaScriptEnabled\s*\(\s*true\s*\)",
        title: "JavaScript enabled in WebView",
        severity: Severity::Low,
        description: "JavaScript execution is enabled; combined with untrusted content this enables XSS-style attacks.",
        remediation: "Enable JavaScript only for trusted, fixed origins.",
    },
    Rule {
        id: "CONTENT_ACCESS",
        pattern: r"setAllowContentAccess\s*\(\s*true\s*\)",
        title: "Content provider access enabled in WebView",
        severity: Severity::Low,
        description: "WebView may load content:// URLs.",
        remediation: "Set setAllowContentAccess(false) unless required.",
    },
    Rule {
        id: "WEBVIEW_DEBUGGING",
        pattern: r"setWebContentsDebuggingEnabled\s*\(\s*true\s*\)",
        title: "WebView debugging enabled",
        severity: Severity::Medium,
        description: "Remote WebView debugging is enabled; guard it with a debug-build check.",
        remediation: "Enable only when BuildConfig.DEBUG.",
    },
    Rule {
        id: "INSECURE_SSL_ERROR",
        pattern: r"(?s)onReceivedSslError\s*\([^)]*\)\s*\{[^}]*\.proceed\s*\(\s*\)",
        title: "SSL Error Ignored in WebView",
        severity: Severity::High,
        description: "onReceivedSslError calls handler.proceed(), accepting invalid certificates.",
        remediation: "Call handler.cancel() on SSL errors.",
    },
];

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct WebViewFinding {
    pub rule: &'static str,
    pub severity: Severity,
    pub title: &'static str,
    pub description: &'static str,
    pub location: String,
    pub line: usize,
    pub snippet: String,
    pub remediation: &'static str,
}

fn compiled(rules: &'static [Rule], cell: &'static OnceLock<Vec<Regex>>) -> &'static [Regex] {
    cell.get_or_init(|| {
        rules
            .iter()
            .map(|r| Regex::new(r.pattern).expect("static webview regex"))
            .collect()
    })
}

fn scan_with(
    rules: &'static [Rule],
    res: &[Regex],
    file: &str,
    text: &str,
    out: &mut Vec<WebViewFinding>,
) {
    for (rule, re) in rules.iter().zip(res) {
        // Like the Python: one finding per rule per file (first match, ±50 chars of context).
        let Some(m) = re.find(text) else { continue };
        let start = text[..m.start()]
            .char_indices()
            .rev()
            .nth(49)
            .map_or(0, |(i, _)| i);
        let end = text[m.end()..]
            .char_indices()
            .nth(50)
            .map_or(text.len(), |(i, _)| m.end() + i);
        out.push(WebViewFinding {
            rule: rule.id,
            severity: rule.severity,
            title: rule.title,
            description: rule.description,
            location: file.to_string(),
            line: line_of(text, m.start()),
            snippet: clip(text[start..end].trim(), 300),
            remediation: rule.remediation,
        });
    }
}

/// Scan one file; `.smali` uses the smali signatures, `.java`/`.kt` the source rules.
pub fn scan_text(file: &str, text: &str) -> Vec<WebViewFinding> {
    static SMALI: OnceLock<Vec<Regex>> = OnceLock::new();
    static SRC: OnceLock<Vec<Regex>> = OnceLock::new();
    let mut out = Vec::new();
    if file.ends_with(".smali") {
        scan_with(
            SMALI_RULES,
            compiled(SMALI_RULES, &SMALI),
            file,
            text,
            &mut out,
        );
    } else {
        scan_with(
            SOURCE_RULES,
            compiled(SOURCE_RULES, &SRC),
            file,
            text,
            &mut out,
        );
    }
    out
}

/// Scan a decompiled tree (or one file), capped at [`MAX_FINDINGS`].
pub fn scan_dir(root: &Path) -> Vec<WebViewFinding> {
    let mut out = Vec::new();
    for_each_text_file(root, &["smali", "java", "kt"], |file, text| {
        if out.len() < MAX_FINDINGS {
            out.extend(scan_text(file, text));
            out.truncate(MAX_FINDINGS);
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(f: &[WebViewFinding]) -> Vec<&str> {
        f.iter().map(|x| x.rule).collect()
    }

    #[test]
    fn smali_signatures() {
        let smali = "invoke-virtual {v0, v1, v2}, Landroid/webkit/WebView;->addJavascriptInterface(Ljava/lang/Object;Ljava/lang/String;)V\n\
                     invoke-virtual {v3, v4}, Landroid/webkit/WebSettings;->setAllowFileAccess(Z)V\n\
                     const/4 v4, 0x1\n\
                     .method public onReceivedSslError(Landroid/webkit/WebView;Landroid/webkit/SslErrorHandler;Landroid/net/http/SslError;)V\n\
                     invoke-virtual {p2}, Landroid/webkit/SslErrorHandler;->proceed()V\n";
        let f = scan_text("smali/A.smali", smali);
        assert_eq!(
            rules(&f),
            vec!["JS_BRIDGE_RCE", "ALLOW_FILE_ACCESS", "INSECURE_SSL_ERROR"]
        );
        assert_eq!(f[0].severity, Severity::Critical);
        assert_eq!(f[0].line, 1);
    }

    #[test]
    fn java_settings() {
        let src = "WebSettings s = w.getSettings();\ns.setJavaScriptEnabled(true);\ns.setAllowUniversalAccessFromFileURLs(true);\ns.setAllowFileAccess(false);\nw.addJavascriptInterface(new Bridge(), \"app\");\nWebView.setWebContentsDebuggingEnabled(true);\npublic void onReceivedSslError(WebView v, SslErrorHandler h, SslError e) { h.proceed(); }";
        let f = scan_text("A.java", src);
        let r = rules(&f);
        for want in [
            "JS_ENABLED",
            "UNIVERSAL_FILE_ACCESS",
            "JS_BRIDGE_RCE",
            "WEBVIEW_DEBUGGING",
            "INSECURE_SSL_ERROR",
        ] {
            assert!(r.contains(&want), "missing {want}: {r:?}");
        }
        assert!(!r.contains(&"ALLOW_FILE_ACCESS"));
    }

    #[test]
    fn safe_source_is_clean() {
        let src = "s.setAllowFileAccess(false); h.cancel();";
        assert!(scan_text("A.java", src).is_empty());
    }

    #[test]
    fn scan_dir_mixes_smali_and_java() {
        let dir = std::env::temp_dir().join(format!("wv-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("A.java"), "s.setJavaScriptEnabled(true);").unwrap();
        std::fs::write(dir.join("B.txt"), "s.setJavaScriptEnabled(true);").unwrap();
        let f = scan_dir(&dir);
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].location, "A.java");
        std::fs::remove_dir_all(&dir).ok();
    }
}
