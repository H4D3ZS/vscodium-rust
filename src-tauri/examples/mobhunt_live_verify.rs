//! Live verification of the MobHunt mobile static-audit engine against a
//! synthesized, intentionally-leaky app bundle on disk (a temp dir this
//! process creates and removes — no real app, no external anything).
//!
//! Plants secrets whose shapes match MobHunt's own detection patterns (AWS
//! access key, Stripe live key, a private-key header) plus an API endpoint in
//! an iOS-style bundle (an `Info.plist` makes the engine classify it iOS), then
//! asserts `scan_bundle_dir` finds them, classifies severity, and surfaces the
//! endpoint — the real `MobHuntEngine` path the gpui panel calls.
//!
//! Run with: cargo run --example mobhunt_live_verify

use std::fs;
use std::path::PathBuf;

use vscode_rust_app_lib::domain::mobhunt::MobHuntEngine;

fn main() {
    let mut failures = 0u32;
    let mut check = |label: &str, cond: bool| {
        println!("  [{}] {label}", if cond { "PASS" } else { "FAIL" });
        if !cond {
            failures += 1;
        }
    };

    // ── Build a throwaway leaky bundle ───────────────────────────────────────
    let dir: PathBuf = std::env::temp_dir().join(format!("mobhunt-fixture-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("mkdir fixture");

    // Info.plist -> engine classifies the bundle as iOS.
    fs::write(
        dir.join("Info.plist"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
  <key>CFBundleIdentifier</key><string>com.example.leaky</string>
  <key>CFBundleName</key><string>LeakyApp</string>
</dict></plist>"#,
    )
    .unwrap();

    // Source carrying real-shaped secrets. These match MobHunt's patterns and
    // are NOT all-x/0 placeholders, so they survive the placeholder filter.
    // (Fabricated values for a local test — not live credentials.)
    let swift = r#"
import Foundation

struct ApiConfig {
    // AWS access key id shape: AKIA + 16 upper/digits
    static let awsKey = "AKIA1A2B3C4D5E6F7G8H"
    // Stripe live secret: sk_live_ + >=20 alnum
    static let stripe = "REDACTED-STRIPE-TEST-KEY"
    static let apiBase = "https://api.leaky-example.com/v1/users"
    // A private key pasted into source (a real and common leak shape). Kept in
    // a scanned file type on purpose: MobHunt's code-path allowlist does not
    // include bare `.key`/`.pem` assets, so a standalone key file is skipped —
    // see the note printed at the end of this run.
    static let signingKey = "-----BEGIN RSA PRIVATE KEY-----MIIEowIBAAKCAQEA-----END RSA PRIVATE KEY-----"
}

func boot() {
    print("configured \(ApiConfig.awsKey) \(ApiConfig.stripe) \(ApiConfig.apiBase)")
}
"#;
    fs::write(dir.join("ApiConfig.swift"), swift).unwrap();

    // Also drop a standalone key file to demonstrate the file-type gap: this
    // is NOT scanned (`.key` isn't in the code-path allowlist), which is why
    // the PEM above is embedded in the Swift source instead.
    fs::write(
        dir.join("signing.key"),
        "-----BEGIN RSA PRIVATE KEY-----\nMIIEowIBAAKCAQEArandombase64looking==\n-----END RSA PRIVATE KEY-----\n",
    )
    .unwrap();

    println!("== MobHunt static audit of a synthesized leaky iOS bundle ==");
    println!("  fixture: {}", dir.display());

    let report = MobHuntEngine::scan_bundle_dir(&dir);

    match report {
        Ok(r) => {
            println!(
                "  files scanned: {}, findings: {} (crit {}, high {}, med {}, low {})",
                r.files_scanned, r.total_findings, r.critical_count, r.high_count, r.medium_count, r.low_count
            );
            for f in r.findings.iter().take(20) {
                println!("    - [{:?}] {} @ {}:{}", f.severity, f.title, f.file_path, f.line);
            }

            check("the scan examined files", r.files_scanned > 0);
            check("findings were produced", r.total_findings > 0);

            let titles: String = r.findings.iter().map(|f| f.title.to_lowercase()).collect::<Vec<_>>().join(" | ");
            check("AWS access key detected", titles.contains("aws"));
            check("Stripe key detected", titles.contains("stripe"));
            check("private key detected", titles.contains("private key"));

            check(
                "hardcoded_secrets bucket is populated",
                !r.hardcoded_secrets.is_empty(),
            );
            check(
                "the API endpoint was surfaced",
                r.api_endpoints.iter().any(|e| e.contains("api.leaky-example.com")),
            );
            check(
                "bundle classified as iOS",
                format!("{:?}", r.target_app.platform).to_lowercase().contains("ios"),
            );
        }
        Err(e) => {
            println!("  scan errored: {e}");
            check("scan_bundle_dir succeeded", false);
        }
    }

    let _ = fs::remove_dir_all(&dir);

    println!();
    println!(
        "NOTE: MobHunt's code-path allowlist (mod.rs) does not include bare .key/.pem/.cert\n\
         asset files, so a standalone key file is skipped — the private-key *pattern* works\n\
         (verified above via the PEM embedded in source), but key files dropped beside the\n\
         code are not read. Widening the allowlist to credential-bearing asset extensions is\n\
         a real, bounded follow-up; left as a flagged finding rather than silently scoped in."
    );
    println!();
    if failures == 0 {
        println!("ALL CHECKS PASSED — MobHunt finds planted secrets + endpoint in a real bundle on disk.");
    } else {
        println!("{failures} CHECK(S) FAILED.");
        std::process::exit(1);
    }
}
