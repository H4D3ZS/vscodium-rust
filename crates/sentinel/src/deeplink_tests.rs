use crate::deeplink::*;
use crate::scan_common::Severity;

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
