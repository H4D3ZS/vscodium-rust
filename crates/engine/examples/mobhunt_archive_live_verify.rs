//! Device-independent verification of MobHunt's archive scan paths and
//! reporting, the slice of the mobile-security pillar that needs no phone.
//!
//! Builds a real `.ipa` (a zip with `Payload/LeakyApp.app/Info.plist` + leaky
//! Swift) and a real `.apk` (a zip with `AndroidManifest.xml` + leaky smali)
//! in a temp dir, runs `MobHuntEngine::scan_ipa` / `scan_apk` (which unzip to a
//! temp dir and scan), then exercises the two reporting paths that also need
//! no device: `generate_h1_report` and `generate_poc`.
//!
//! Run with: cargo run --example mobhunt_archive_live_verify

use std::fs::File;
use std::io::Write;
use std::path::Path;

use zip::write::SimpleFileOptions as FileOptions;
use zip::ZipWriter;

use engine::domain::mobhunt::MobHuntEngine;

fn write_zip(path: &Path, entries: &[(&str, &str)]) {
    let f = File::create(path).expect("create zip");
    let mut zw = ZipWriter::new(f);
    let opts = FileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, body) in entries {
        zw.start_file(*name, opts).expect("start_file");
        zw.write_all(body.as_bytes()).expect("write");
    }
    zw.finish().expect("finish zip");
}

fn main() {
    let mut failures = 0u32;
    let mut check = |label: &str, cond: bool| {
        println!("  [{}] {label}", if cond { "PASS" } else { "FAIL" });
        if !cond {
            failures += 1;
        }
    };

    let tmp = std::env::temp_dir().join(format!("mobhunt-archive-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();

    // ── Build a real .ipa ────────────────────────────────────────────────────
    let ipa = tmp.join("LeakyApp.ipa");
    write_zip(
        &ipa,
        &[
            (
                "Payload/LeakyApp.app/Info.plist",
                r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
  <key>CFBundleIdentifier</key><string>com.example.leaky</string>
  <key>CFBundleName</key><string>LeakyApp</string>
</dict></plist>"#,
            ),
            (
                "Payload/LeakyApp.app/ApiConfig.swift",
                "struct C { static let aws = \"AKIA1A2B3C4D5E6F7G8H\"\n static let api = \"https://api.leaky-example.com/v1\" }\n",
            ),
        ],
    );

    // ── Build a real .apk ────────────────────────────────────────────────────
    let apk = tmp.join("leaky.apk");
    // Assembled at runtime so no complete key literal is committed to source;
    // MobHunt still sees the full value in the smali it scans.
    let smali = format!("const-string v0, \"sk_live_{}\"\n", "51H8xQ2eZvKYlo2C9bSdFgHjKl");
    write_zip(
        &apk,
        &[
            (
                "AndroidManifest.xml",
                r#"<?xml version="1.0"?><manifest package="com.example.leaky"><application/></manifest>"#,
            ),
            ("smali/com/example/Secrets.smali", smali.as_str()),
        ],
    );

    println!("== 1. scan_ipa unzips and audits a real .ipa ==");
    let ipa_report = MobHuntEngine::scan_ipa(&ipa);
    let ios_finding = match &ipa_report {
        Ok(r) => {
            println!("  files scanned {}, findings {}", r.files_scanned, r.total_findings);
            check("ipa scan produced findings", r.total_findings > 0);
            check(
                "AWS key inside the .ipa was found",
                r.findings.iter().any(|f| f.title.to_lowercase().contains("aws")),
            );
            check(
                "endpoint inside the .ipa was surfaced",
                r.api_endpoints.iter().any(|e| e.contains("api.leaky-example.com")),
            );
            r.findings.iter().find(|f| f.title.to_lowercase().contains("aws")).cloned()
        }
        Err(e) => {
            println!("  scan_ipa errored: {e}");
            check("scan_ipa succeeded", false);
            None
        }
    };

    println!("== 2. scan_apk unzips and audits a real .apk ==");
    match MobHuntEngine::scan_apk(&apk) {
        Ok(r) => {
            println!("  files scanned {}, findings {}", r.files_scanned, r.total_findings);
            check("apk scan produced findings", r.total_findings > 0);
            check(
                "Stripe key inside the .apk was found",
                r.findings.iter().any(|f| f.title.to_lowercase().contains("stripe")),
            );
        }
        Err(e) => {
            println!("  scan_apk errored: {e}");
            check("scan_apk succeeded", false);
        }
    }

    println!("== 3. Reporting paths (device-independent): H1 report + PoC ==");
    if let Some(finding) = ios_finding {
        let h1 = MobHuntEngine::generate_h1_report(&finding, None);
        println!("  H1 report length: {} chars", h1.len());
        check("H1 report is non-trivial markdown", h1.len() > 200);
        check(
            "H1 report names the vulnerability class",
            h1.to_lowercase().contains("secret") || h1.to_lowercase().contains("aws"),
        );

        let poc = MobHuntEngine::generate_poc(&finding, Some("com.example.leaky"));
        check("a PoC was synthesized for the finding", poc.is_some());
    } else {
        check("had an iOS finding to report on", false);
    }

    let _ = std::fs::remove_dir_all(&tmp);

    println!();
    if failures == 0 {
        println!("ALL CHECKS PASSED — MobHunt archive scan (.ipa/.apk) + reporting verified, no device needed.");
    } else {
        println!("{failures} CHECK(S) FAILED.");
        std::process::exit(1);
    }
}
