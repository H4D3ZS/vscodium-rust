//! SSL pinning detector — port of FBH `ssl_pin_detector.py`, extended to Java/Kotlin,
//! Android network-security-config XML, iOS plist and ObjC/Swift (AFNetworking, TrustKit).

use crate::scan_common::{clip, for_each_text_file, line_of};
use regex::Regex;
use serde::Serialize;
use std::path::Path;
use std::sync::OnceLock;

/// Stop collecting after this many matches (a pinning-heavy app can hit tens of thousands).
pub const MAX_MATCHES: usize = 5000;

const EXTS: &[&str] = &[
    "smali", "java", "kt", "xml", "plist", "m", "mm", "h", "swift", "strings",
];

/// Category → alternation of patterns. The first five are the Python defaults verbatim.
const PATTERNS: &[(&str, &[&str])] = &[
    (
        "OkHttp Certificate Pinning",
        &[
            r"Lcom/squareup/okhttp/CertificatePinner;",
            r"Lokhttp3/CertificatePinner;",
            r"setCertificatePinner",
            r"CertificatePinner\.Builder",
            r#"\.add\(\s*"[^"]+"\s*,\s*"sha(?:1|256)/[A-Za-z0-9+/=]+""#,
        ],
    ),
    (
        "TrustManager Override",
        &[r"Ljavax/net/ssl/X509TrustManager;", r"checkServerTrusted"],
    ),
    (
        "Network Security Config",
        &[
            r"network_security_config",
            r"pin-set",
            r"trust-anchors",
            r"<pin\s+digest=",
        ],
    ),
    (
        "Custom SSL Pinning",
        &[r"SSLPinning", r"PinningTrustManager", r"CertificatePinner"],
    ),
    (
        "Conscrypt SSL",
        &[r"Lorg/conscrypt", r"ConscryptEngineSocket"],
    ),
    (
        "AFNetworking Pinning",
        &[
            r"AFSSLPinningMode",
            r"AFSecurityPolicy",
            r"pinnedCertificates",
            r"setPinnedCertificates",
        ],
    ),
    (
        "TrustKit",
        &[
            r"TrustKit",
            r"TSKPinnedDomains",
            r"TSKPublicKeyHashes",
            r"TSKSPKIHashes",
            r"TSKConfiguration",
        ],
    ),
    (
        "iOS ATS Pinned Domains",
        &[
            r"NSPinnedDomains",
            r"NSPinnedLeafIdentities",
            r"NSPinnedCAIdentities",
        ],
    ),
];

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PinMatch {
    pub category: &'static str,
    pub file: String,
    pub line: usize,
    pub preview: String,
}

fn compiled() -> &'static Vec<(&'static str, Regex)> {
    static RE: OnceLock<Vec<(&'static str, Regex)>> = OnceLock::new();
    RE.get_or_init(|| {
        PATTERNS
            .iter()
            .map(|(cat, pats)| (*cat, Regex::new(&pats.join("|")).expect("static pin regex")))
            .collect()
    })
}

/// Scan one file's text. Like the Python, each regex hit is its own match.
pub fn scan_text(file: &str, text: &str) -> Vec<PinMatch> {
    let mut out = Vec::new();
    for (category, re) in compiled() {
        for m in re.find_iter(text) {
            out.push(PinMatch {
                category,
                file: file.to_string(),
                line: line_of(text, m.start()),
                preview: clip(m.as_str().trim(), 200),
            });
        }
    }
    out
}

/// Scan a decompiled tree (or single file). Results are capped at [`MAX_MATCHES`].
pub fn scan_dir(root: &Path) -> Vec<PinMatch> {
    let mut out = Vec::new();
    for_each_text_file(root, EXTS, |file, text| {
        if out.len() < MAX_MATCHES {
            out.extend(scan_text(file, text));
            out.truncate(MAX_MATCHES);
        }
    });
    out
}

/// Markdown report grouped by category (first 5 per category, as the Python does).
pub fn report_markdown(matches: &[PinMatch]) -> String {
    if matches.is_empty() {
        return "# SSL Pinning Detection Report\n\nNo SSL pinning detected\n".into();
    }
    let mut md = format!(
        "# SSL Pinning Detection Report\n\n## Summary\n\n**Total Patterns Found**: {}\n\n## SSL Pinning Implementations Detected\n\n",
        matches.len()
    );
    let mut cats: Vec<&str> = Vec::new();
    for m in matches {
        if !cats.contains(&m.category) {
            cats.push(m.category);
        }
    }
    for cat in cats {
        let group: Vec<_> = matches.iter().filter(|m| m.category == cat).collect();
        md.push_str(&format!("### {cat} ({} matches)\n\n", group.len()));
        for m in group.iter().take(5) {
            md.push_str(&format!(
                "**File**: `{}`\n**Line**: {}\n**Code**: `{}`\n\n",
                m.file, m.line, m.preview
            ));
        }
        if group.len() > 5 {
            md.push_str(&format!("*...and {} more matches*\n\n", group.len() - 5));
        }
    }
    md.push_str(
        "## Bypass Recommendations\n\n\
         - Dynamic: use the Frida pinning-bypass presets (`frida_presets`).\n\
         - Static: decompile, remove/modify the pinning code, rebuild and re-sign.\n\
         - Network: install a proxy CA on the device and intercept with mitmproxy/Burp.\n",
    );
    md
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cats(ms: &[PinMatch]) -> Vec<&'static str> {
        ms.iter().map(|m| m.category).collect()
    }

    #[test]
    fn detects_android_network_security_config() {
        let xml = "<network-security-config>\n <domain-config>\n  <pin-set>\n   <pin digest=\"SHA-256\">AAAA=</pin>\n  </pin-set>\n </domain-config>\n</network-security-config>";
        let ms = scan_text("res/xml/nsc.xml", xml);
        assert!(cats(&ms).iter().all(|c| *c == "Network Security Config"));
        assert_eq!(ms[0].line, 3);
        assert!(ms.iter().any(|m| m.preview == "<pin digest="));
    }

    #[test]
    fn detects_okhttp_in_smali_and_java() {
        let smali = "iget-object v0, p0, Lcom/ex/Net;->pinner:Lokhttp3/CertificatePinner;\n";
        assert!(cats(&scan_text("a.smali", smali)).contains(&"OkHttp Certificate Pinning"));
        let java = r#"new CertificatePinner.Builder().add("api.example.com", "sha256/AbCd+/12=").build();"#;
        let ms = scan_text("A.java", java);
        assert!(cats(&ms).contains(&"OkHttp Certificate Pinning"));
        assert!(cats(&ms).contains(&"Custom SSL Pinning"));
    }

    #[test]
    fn detects_ios_plist_and_objc() {
        let plist = "<key>NSPinnedDomains</key>\n<dict/>";
        assert_eq!(
            cats(&scan_text("Info.plist", plist)),
            vec!["iOS ATS Pinned Domains"]
        );
        let objc = "AFSecurityPolicy *p = [AFSecurityPolicy policyWithPinningMode:AFSSLPinningModeCertificate];\nkTSKPinnedDomains";
        let c = cats(&scan_text("a.m", objc));
        assert!(c.contains(&"AFNetworking Pinning"));
        assert!(c.contains(&"TrustKit"));
    }

    #[test]
    fn clean_source_has_no_matches_and_report_says_so() {
        assert!(scan_text("a.java", "class A { void f() {} }").is_empty());
        assert!(report_markdown(&[]).contains("No SSL pinning detected"));
    }

    #[test]
    fn scan_dir_walks_and_reports() {
        let dir = std::env::temp_dir().join(format!("sslpin-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("smali")).unwrap();
        std::fs::write(dir.join("smali/A.smali"), "invoke checkServerTrusted\n").unwrap();
        std::fs::write(dir.join("notes.bin"), "checkServerTrusted").unwrap();
        let ms = scan_dir(&dir);
        assert_eq!(ms.len(), 1);
        assert_eq!(ms[0].category, "TrustManager Override");
        let md = report_markdown(&ms);
        assert!(md.contains("TrustManager Override (1 matches)"));
        std::fs::remove_dir_all(&dir).ok();
    }
}
