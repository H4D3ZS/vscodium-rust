//! Device-independent verification of the iOS **dev** packaging tool —
//! `ios_package_app` — the build-side of the iOS mobile-dev pillar that needs
//! no phone. (Install/launch/mirror ON a device is the part that genuinely
//! requires hardware; building the installable artifact does not.)
//!
//! Packages a dummy Mach-O-stand-in "binary" into a real `.ipa`, then proves
//! the output is a well-formed iOS bundle three ways: the zip has the
//! `Payload/<name>.app/{executable,Info.plist}` layout, the Info.plist carries
//! the requested bundle id/version, and MobHunt's own `scan_ipa` accepts the
//! produced archive and classifies it iOS. Signing degrades to "unsigned" with
//! an explanatory note when no signer is on PATH — asserted as correct.
//!
//! Run with: cargo run --example ios_packaging_live_verify

use std::io::Read;

use engine::domain::mobhunt::MobHuntEngine;
use engine::domain::mobile::ios_package::{ios_package_app, PackageRequest};

fn main() {
    let mut failures = 0u32;
    let mut check = |label: &str, cond: bool| {
        println!("  [{}] {label}", if cond { "PASS" } else { "FAIL" });
        if !cond {
            failures += 1;
        }
    };

    let tmp = std::env::temp_dir().join(format!("ios-pkg-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();

    // A stand-in for the compiled ARM64 Mach-O. ios_package_app only requires
    // it to be a real file (it copies it in as CFBundleExecutable); the bytes
    // are a recognizable Mach-O magic + filler so it's not empty.
    let bin = tmp.join("DemoApp.bin");
    let mut bytes = vec![0xCFu8, 0xFA, 0xED, 0xFE]; // Mach-O 64-bit magic (LE)
    bytes.extend(std::iter::repeat(0x90).take(4096));
    std::fs::write(&bin, &bytes).unwrap();

    println!("== 1. ios_package_app builds an .ipa from a binary ==");
    let result = ios_package_app(PackageRequest {
        binary: bin.display().to_string(),
        app_name: "DemoApp".into(),
        bundle_id: "com.example.demoapp".into(),
        version: Some("2.3".into()),
        min_os: Some("15.0".into()),
        cert_p12: None,
        cert_password: None,
        mobileprovision: None,
        out_dir: Some(tmp.display().to_string()),
    });

    let ipa_path = match result {
        Ok(r) => {
            println!("  ipa: {}", r.ipa);
            println!("  signed_with: {} | notes: {:?}", r.signed_with, r.notes);
            check("packaging reported an .ipa path", !r.ipa.is_empty());
            check(
                "the .ipa file exists on disk",
                std::path::Path::new(&r.ipa).is_file(),
            );
            // No signer on PATH in this environment -> must degrade to
            // "unsigned" WITH an explanatory note, not fail.
            check(
                "unsigned build is explained, not silently broken",
                r.signed_with != "unsigned"
                    || r.notes.iter().any(|n| n.to_lowercase().contains("sign")),
            );
            r.ipa
        }
        Err(e) => {
            println!("  packaging errored: {e}");
            check("ios_package_app succeeded", false);
            String::new()
        }
    };

    if !ipa_path.is_empty() {
        println!("== 2. the .ipa is a well-formed iOS bundle zip ==");
        let f = std::fs::File::open(&ipa_path).unwrap();
        let mut zip = zip::ZipArchive::new(f).expect("ipa is a valid zip");
        let names: Vec<String> = (0..zip.len())
            .map(|i| {
                zip.by_index(i)
                    .unwrap()
                    .name()
                    .unwrap_or_default()
                    .to_string()
            })
            .collect();
        check(
            "contains Payload/DemoApp.app/Info.plist",
            names.iter().any(|n| {
                n.replace('\\', "/")
                    .ends_with("Payload/DemoApp.app/Info.plist")
                    || n.replace('\\', "/")
                        .contains("Payload/DemoApp.app/Info.plist")
            }),
        );
        check(
            "contains the executable at Payload/DemoApp.app/DemoApp",
            names
                .iter()
                .any(|n| n.replace('\\', "/").contains("Payload/DemoApp.app/DemoApp")),
        );

        // Info.plist carries the requested identity.
        let plist = names
            .iter()
            .find(|n| n.replace('\\', "/").contains("Info.plist"))
            .cloned();
        if let Some(p) = plist {
            let mut s = String::new();
            zip.by_name(&p).unwrap().read_to_string(&mut s).ok();
            check(
                "Info.plist carries the requested bundle id",
                s.contains("com.example.demoapp"),
            );
            check(
                "Info.plist carries the requested version",
                s.contains("2.3"),
            );
        } else {
            check("found Info.plist to inspect", false);
        }

        println!("== 3. MobHunt accepts the produced .ipa and classifies it iOS ==");
        match MobHuntEngine::scan_ipa(std::path::Path::new(&ipa_path)) {
            Ok(r) => {
                check(
                    "scan_ipa accepted the packaged archive",
                    r.files_scanned > 0,
                );
                check(
                    "scan classifies the packaged bundle as iOS",
                    format!("{:?}", r.target_app.platform)
                        .to_lowercase()
                        .contains("ios"),
                );
            }
            Err(e) => {
                println!("  scan_ipa errored: {e}");
                check("scan_ipa accepted the packaged archive", false);
            }
        }
    }

    let _ = std::fs::remove_dir_all(&tmp);

    println!();
    if failures == 0 {
        println!("ALL CHECKS PASSED — iOS packaging produces a well-formed, scannable .ipa with no device.");
    } else {
        println!("{failures} CHECK(S) FAILED.");
        std::process::exit(1);
    }
}
