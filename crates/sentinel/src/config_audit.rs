//! Config audit — port of FBH `config_analyzer.py` (iOS Info.plist ATS / file sharing /
//! URL schemes, sensitive files, staging leaks) plus the Android manifest and
//! network-security-config checks (debuggable, backup, cleartext traffic).
//! Binary plists are skipped (convert with `plutil -convert xml1` first).

use crate::scan_common::{clip, for_each_text_file, line_of, xml_attrs, Severity};
use regex::Regex;
use serde::Serialize;
use std::collections::HashMap;
use std::path::Path;
use walkdir::WalkDir;

/// Staging-keyword hits kept per keyword (the Python took the first 5 grep lines).
const STAGING_PER_KEYWORD: usize = 5;
const STAGING_KEYWORDS: &[&str] = &["staging", "uat.", "dev.", "test.", "localhost"];
const STAGING_EXTS: &[&str] = &[
    "plist",
    "json",
    "xml",
    "strings",
    "swift",
    "m",
    "mm",
    "java",
    "kt",
    "smali",
    "js",
    "html",
    "yml",
    "yaml",
    "properties",
    "txt",
    "cfg",
    "conf",
    "ini",
];
const SENSITIVE_EXTS: &[(&str, &str)] = &[
    ("p12", "Certificate/Key container"),
    ("pem", "Certificate/Key file"),
    ("key", "Private Key"),
    ("db", "Database file"),
    ("sqlite", "Database file"),
    ("kdbx", "Keepass Database"),
    ("env", "Environment Config"),
];
/// Most sensitive-file findings reported per scan.
const MAX_SENSITIVE: usize = 200;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ConfigFinding {
    pub severity: Severity,
    pub category: &'static str,
    pub title: String,
    pub description: String,
    pub location: String,
    pub poc: Option<String>,
    pub remediation: &'static str,
}

fn finding(
    sev: Severity,
    cat: &'static str,
    title: &str,
    desc: &str,
    loc: &str,
    fix: &'static str,
) -> ConfigFinding {
    ConfigFinding {
        severity: sev,
        category: cat,
        title: title.into(),
        description: desc.into(),
        location: loc.into(),
        poc: None,
        remediation: fix,
    }
}

fn plist_true(plist: &str, key: &str) -> bool {
    Regex::new(&format!(r"<key>{}</key>\s*<true\s*/>", regex::escape(key)))
        .map(|r| r.is_match(plist))
        .unwrap_or(false)
}

/// Audit an XML `Info.plist`.
pub fn audit_plist(loc: &str, plist: &str) -> Vec<ConfigFinding> {
    let mut out = Vec::new();
    if plist_true(plist, "NSAllowsArbitraryLoads") {
        out.push(finding(
            Severity::High, "NETWORK_SECURITY", "Insecure App Transport Security (ATS)",
            "The app allows arbitrary HTTP loads (NSAllowsArbitraryLoads=true). This disables ATS protections.",
            loc, "Set NSAllowsArbitraryLoads to false and use specific NSExceptionDomains if absolutely necessary.",
        ));
    }
    if plist_true(plist, "NSExceptionAllowsInsecureHTTPLoads") {
        out.push(finding(
            Severity::Medium,
            "NETWORK_SECURITY",
            "ATS exception allows insecure HTTP",
            "A domain exception sets NSExceptionAllowsInsecureHTTPLoads=true.",
            loc,
            "Remove the exception or migrate the domain to HTTPS.",
        ));
    }
    if plist_true(plist, "UIFileSharingEnabled")
        || plist_true(plist, "LSSupportsOpeningDocumentsInPlace")
    {
        out.push(finding(
            Severity::Medium, "DATA_STORAGE", "iTunes File Sharing Enabled",
            "The app allows file sharing via iTunes (UIFileSharingEnabled or LSSupportsOpeningDocumentsInPlace). Sensitive data in Documents/ directory might be exposed.",
            loc, "Ensure no sensitive data is stored in the Documents directory, or disable file sharing.",
        ));
    }
    for scheme in crate::deeplink::plist_url_schemes(plist) {
        out.push(finding(
            Severity::Info, "ATTACK_SURFACE", &format!("Exposed URL Scheme: {scheme}://"),
            &format!("The app registers the URL scheme '{scheme}'. This is an attack vector for deep link hijacking or logic flaws."),
            loc, "Validate all inputs from deep links. Ensure verify_origin is implemented where applicable.",
        ));
    }
    out
}

/// Audit an `AndroidManifest.xml`.
pub fn audit_manifest(loc: &str, xml: &str) -> Vec<ConfigFinding> {
    let Some(app) = Regex::new(r"(?s)<application\b([^>]*)>")
        .ok()
        .and_then(|r| r.captures(xml))
    else {
        return vec![];
    };
    let a = xml_attrs(&app[1]);
    let is_true = |k: &str| a.get(k).is_some_and(|v| v == "true");
    let mut out = Vec::new();
    if is_true("debuggable") {
        out.push(finding(
            Severity::High, "DEBUG", "Application is debuggable",
            "android:debuggable=\"true\" lets anyone attach a debugger and read app data via run-as.",
            loc, "Remove android:debuggable (release builds must not set it).",
        ));
    }
    if is_true("testOnly") {
        out.push(finding(
            Severity::Medium,
            "DEBUG",
            "Application is marked testOnly",
            "android:testOnly=\"true\" builds are not meant for distribution.",
            loc,
            "Build a release variant without testOnly.",
        ));
    }
    match a.get("allowBackup").map(String::as_str) {
        Some("true") => out.push(finding(
            Severity::Medium,
            "DATA_STORAGE",
            "Backup allowed",
            "android:allowBackup=\"true\" lets `adb backup` / cloud backup extract app data.",
            loc,
            "Set android:allowBackup=\"false\" or restrict with backup rules.",
        )),
        None => out.push(finding(
            Severity::Low,
            "DATA_STORAGE",
            "Backup allowed (default)",
            "android:allowBackup is not set; the platform default is true.",
            loc,
            "Set android:allowBackup=\"false\" explicitly.",
        )),
        _ => {}
    }
    if is_true("usesCleartextTraffic") {
        out.push(finding(
            Severity::High,
            "NETWORK_SECURITY",
            "Cleartext traffic permitted",
            "android:usesCleartextTraffic=\"true\" allows plain HTTP.",
            loc,
            "Remove the attribute or set it to false; use HTTPS everywhere.",
        ));
    }
    out
}

/// Audit a `network-security-config` XML (cleartext, user-CA trust outside debug-overrides).
pub fn audit_network_config(loc: &str, xml: &str) -> Vec<ConfigFinding> {
    let live = Regex::new(r"(?s)<debug-overrides\b.*?</debug-overrides>")
        .map(|r| r.replace_all(xml, "").into_owned())
        .unwrap_or_else(|_| xml.to_string());
    let mut out = Vec::new();
    if live.contains(r#"cleartextTrafficPermitted="true""#) {
        out.push(finding(
            Severity::High,
            "NETWORK_SECURITY",
            "Network security config permits cleartext",
            "cleartextTrafficPermitted=\"true\" is set for a base or domain config.",
            loc,
            "Set cleartextTrafficPermitted=\"false\".",
        ));
    }
    if live.contains(r#"<certificates src="user""#) {
        out.push(finding(
            Severity::Medium,
            "NETWORK_SECURITY",
            "User-installed CAs trusted",
            "A trust-anchors block trusts user-installed certificates in release config.",
            loc,
            "Trust only system CAs outside <debug-overrides>.",
        ));
    }
    out
}

fn scan_sensitive_files(root: &Path, out: &mut Vec<ConfigFinding>) {
    let mut n = 0;
    for e in WalkDir::new(root)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
    {
        let ext = e
            .path()
            .extension()
            .and_then(|x| x.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if let Some((ext, desc)) = SENSITIVE_EXTS.iter().find(|(x, _)| *x == ext) {
            if n >= MAX_SENSITIVE {
                return;
            }
            n += 1;
            let rel = e
                .path()
                .strip_prefix(root)
                .unwrap_or(e.path())
                .to_string_lossy()
                .into_owned();
            out.push(finding(
                Severity::Medium,
                "SENSITIVE_FILES",
                &format!("Sensitive File Found: .{ext}"),
                &format!(
                    "Found a file with extension .{ext} ({desc}): {}",
                    e.file_name().to_string_lossy()
                ),
                &rel,
                "Ensure this file does not contain production secrets or user data.",
            ));
        }
    }
}

fn staging_hits(
    loc: &str,
    text: &str,
    seen: &mut HashMap<&'static str, usize>,
    out: &mut Vec<ConfigFinding>,
) {
    let lower = text.to_lowercase();
    for kw in STAGING_KEYWORDS {
        if let Some(pos) = lower
            .find(kw)
            .filter(|_| seen.get(kw).copied().unwrap_or(0) < STAGING_PER_KEYWORD)
        {
            let line = text
                .lines()
                .nth(line_of(&lower, pos) - 1)
                .unwrap_or("")
                .trim();
            *seen.entry(kw).or_default() += 1;
            let mut f = finding(
                Severity::Low,
                "INFO_LEAK",
                &format!("Potential Environment Leak: {kw}"),
                &format!("Found text indicating non-production environment usage: {kw}"),
                loc,
                "Ensure no dev/staging URLs are compiled into production builds.",
            );
            f.poc = Some(clip(line, 200));
            out.push(f);
        }
    }
}

/// Audit a decompiled APK/IPA tree (or one file).
pub fn scan_dir(root: &Path) -> Vec<ConfigFinding> {
    let mut out = Vec::new();
    let mut seen = HashMap::new();
    for_each_text_file(root, STAGING_EXTS, |loc, text| {
        let name = loc.rsplit('/').next().unwrap_or(loc);
        if name == "AndroidManifest.xml" {
            out.extend(audit_manifest(loc, text));
        } else if name == "Info.plist" {
            out.extend(audit_plist(loc, text));
        } else if text.contains("<network-security-config") {
            out.extend(audit_network_config(loc, text));
        }
        staging_hits(loc, text, &mut seen, &mut out);
    });
    scan_sensitive_files(root, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(f: &[ConfigFinding]) -> Vec<&str> {
        f.iter().map(|x| x.title.as_str()).collect()
    }

    const PLIST: &str = r#"<dict>
<key>NSAppTransportSecurity</key><dict><key>NSAllowsArbitraryLoads</key><true/></dict>
<key>UIFileSharingEnabled</key><true/>
<key>CFBundleURLSchemes</key><array><string>fbapp</string></array>
</dict>"#;

    #[test]
    fn plist_ats_file_sharing_and_schemes() {
        let f = audit_plist("Payload/A.app/Info.plist", PLIST);
        assert_eq!(
            titles(&f),
            vec![
                "Insecure App Transport Security (ATS)",
                "iTunes File Sharing Enabled",
                "Exposed URL Scheme: fbapp://"
            ]
        );
        assert_eq!(f[0].severity, Severity::High);
    }

    #[test]
    fn plist_safe_values_and_web_content_key_do_not_trigger() {
        let p = "<key>NSAllowsArbitraryLoads</key><false/><key>NSAllowsArbitraryLoadsInWebContent</key><true/>";
        assert!(audit_plist("Info.plist", p).is_empty());
    }

    #[test]
    fn manifest_debug_backup_cleartext() {
        let m = r#"<manifest><application android:debuggable="true" android:allowBackup="true" android:usesCleartextTraffic="true" android:label="x"></application></manifest>"#;
        assert_eq!(
            titles(&audit_manifest("AndroidManifest.xml", m)),
            vec![
                "Application is debuggable",
                "Backup allowed",
                "Cleartext traffic permitted"
            ]
        );
        let default = r#"<manifest><application android:label="x"></application></manifest>"#;
        assert_eq!(
            titles(&audit_manifest("m", default)),
            vec!["Backup allowed (default)"]
        );
        let hardened =
            r#"<manifest><application android:allowBackup="false"></application></manifest>"#;
        assert!(audit_manifest("m", hardened).is_empty());
    }

    #[test]
    fn network_config_ignores_debug_overrides() {
        let x = r#"<network-security-config>
 <base-config cleartextTrafficPermitted="true"><trust-anchors><certificates src="system"/></trust-anchors></base-config>
 <debug-overrides><trust-anchors><certificates src="user"/></trust-anchors></debug-overrides>
</network-security-config>"#;
        assert_eq!(
            titles(&audit_network_config("nsc.xml", x)),
            vec!["Network security config permits cleartext"]
        );
        let user = r#"<network-security-config><base-config><trust-anchors><certificates src="user"/></trust-anchors></base-config></network-security-config>"#;
        assert_eq!(
            titles(&audit_network_config("nsc.xml", user)),
            vec!["User-installed CAs trusted"]
        );
    }

    #[test]
    fn scan_dir_finds_sensitive_files_and_staging_with_cap() {
        let dir = std::env::temp_dir().join(format!("cfg-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("Payload/A.app")).unwrap();
        std::fs::write(dir.join("Payload/A.app/Info.plist"), PLIST).unwrap();
        std::fs::write(dir.join("Payload/A.app/cert.P12"), [0u8, 1, 2]).unwrap();
        let cfg: String = (0..9)
            .map(|i| format!("url{i}=https://staging.example.com/{i}\n"))
            .collect();
        std::fs::write(dir.join("Payload/A.app/cfg.json"), cfg).unwrap();
        let f = scan_dir(&dir);
        assert!(f
            .iter()
            .any(|x| x.category == "SENSITIVE_FILES" && x.title == "Sensitive File Found: .p12"));
        assert!(f
            .iter()
            .any(|x| x.title == "Insecure App Transport Security (ATS)"));
        // one finding per file per keyword, one file here
        let leaks: Vec<_> = f.iter().filter(|x| x.category == "INFO_LEAK").collect();
        assert_eq!(leaks.len(), 1);
        assert_eq!(
            leaks[0].poc.as_deref(),
            Some("url0=https://staging.example.com/0")
        );
        std::fs::remove_dir_all(&dir).ok();
    }
}
