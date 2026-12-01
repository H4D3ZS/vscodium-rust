//! Android APK: binary manifest, permissions, components, dex classes.
//! The zip is read in memory with the same rules as the engine's safe archive
//! extraction (`enclosed_name`, no symlinks) plus size, ratio and count caps;
//! no member is ever written to disk.

use crate::analyzer::Analyzer;
use crate::axml::{self, Element};
use crate::dex;
use crate::model::{caps, Confidence, Evidence, Finding, Report, Severity, StringHit, TargetKind};
use std::io::{Cursor, Read};
use zip::ZipArchive;

pub struct Apk;

const MAX_MEMBER: u64 = 48 * 1024 * 1024;
const MAX_TOTAL: u64 = 160 * 1024 * 1024;
const MAX_RATIO: u64 = 200;

const DANGEROUS: &[(&str, Severity)] = &[
    ("READ_SMS", Severity::High),
    ("SEND_SMS", Severity::High),
    ("RECEIVE_SMS", Severity::High),
    ("BIND_ACCESSIBILITY_SERVICE", Severity::High),
    ("REQUEST_INSTALL_PACKAGES", Severity::High),
    ("SYSTEM_ALERT_WINDOW", Severity::Medium),
    ("READ_CALL_LOG", Severity::Medium),
    ("READ_CONTACTS", Severity::Medium),
    ("RECORD_AUDIO", Severity::Medium),
    ("ACCESS_FINE_LOCATION", Severity::Low),
    ("CAMERA", Severity::Low),
    ("MANAGE_EXTERNAL_STORAGE", Severity::Medium),
    ("RECEIVE_BOOT_COMPLETED", Severity::Low),
];

impl Analyzer for Apk {
    fn name(&self) -> &'static str {
        "apk"
    }
    fn kind(&self) -> TargetKind {
        TargetKind::Apk
    }
    fn detect(&self, data: &[u8]) -> bool {
        data.starts_with(b"PK\x03\x04")
            && ZipArchive::new(Cursor::new(data))
                .is_ok_and(|mut z| z.by_name("AndroidManifest.xml").is_ok())
    }
    fn analyze(&self, path: &str, data: &[u8]) -> Result<Report, String> {
        let mut zip = ZipArchive::new(Cursor::new(data)).map_err(|e| e.to_string())?;
        let mut r = Report::new(path, TargetKind::Apk, data.len() as u64);
        let mut budget = MAX_TOTAL;
        list_members(&mut r, &mut zip);
        let manifest = read_member(&mut zip, "AndroidManifest.xml", &mut budget)?;
        let els = axml::parse(&manifest)?;
        manifest_report(&mut r, &els);
        dex_report(&mut r, &mut zip, &mut budget);
        if crate::util::find_ci(data, b"APK Sig Block 42").is_some() {
            r.set("signing_block", "present (v2+), not verified");
        }
        r.limitations.push("signatures are not verified; resources.arsc and native libraries are listed, not decoded".into());
        Ok(r)
    }
}

fn name_of(f: &zip::read::ZipFile<'_, impl Read>) -> String {
    f.name().map(|n| n.into_owned()).unwrap_or_default()
}

/// Read one member with all guards; `budget` is the remaining total bytes.
fn read_member<R: Read + std::io::Seek>(
    zip: &mut ZipArchive<R>,
    name: &str,
    budget: &mut u64,
) -> Result<Vec<u8>, String> {
    let f = zip.by_name(name).map_err(|e| format!("{name}: {e}"))?;
    guard(&f, budget)?;
    let mut buf = Vec::new();
    f.take(MAX_MEMBER)
        .read_to_end(&mut buf)
        .map_err(|e| e.to_string())?;
    *budget = budget.saturating_sub(buf.len() as u64);
    Ok(buf)
}

fn guard(f: &zip::read::ZipFile<'_, impl Read>, budget: &u64) -> Result<(), String> {
    if f.enclosed_name().is_none() {
        return Err(format!(
            "unsafe member path {:?}",
            core_kit::clip(&name_of(f), 80)
        ));
    }
    if f.is_symlink() {
        return Err("symlink member refused".into());
    }
    if f.size() > MAX_MEMBER || f.size() > *budget {
        return Err(format!("member too large ({} bytes)", f.size()));
    }
    if f.compressed_size() > 0 && f.size() / f.compressed_size() > MAX_RATIO && f.size() > (1 << 20)
    {
        return Err("suspicious compression ratio (possible zip bomb)".into());
    }
    Ok(())
}

fn list_members<R: Read + std::io::Seek>(r: &mut Report, zip: &mut ZipArchive<R>) {
    r.set("members", zip.len());
    let mut unsafe_names = Vec::new();
    for i in 0..zip.len().min(caps::MAX_ENTRIES * 4) {
        let Ok(f) = zip.by_index_raw(i) else { continue };
        if f.enclosed_name().is_none() {
            unsafe_names.push(core_kit::clip(&name_of(&f), 80).to_string());
        } else if name_of(&f).starts_with("lib/")
            || name_of(&f).ends_with(".dex")
            || name_of(&f).starts_with("META-INF/")
        {
            r.push_entry(format!("{} ({} bytes)", name_of(&f), f.size()));
        }
    }
    if let Some(first) = unsafe_names.first() {
        let f = Finding::new("apk", "Archive member paths escape the archive root", Severity::High, Confidence::High)
            .with_evidence(Evidence::text("zip central directory", first))
            .limited("such members were skipped; this is a path-traversal (zip-slip) pattern, not proof of intent");
        r.add(f);
    }
}

fn manifest_report(r: &mut Report, els: &[Element]) {
    if let Some(m) = els.iter().find(|e| e.name == "manifest") {
        for k in ["package", "versionName", "versionCode"] {
            if let Some(v) = m.attr(k) {
                r.set(k, v);
            }
        }
    }
    if let Some(s) = els.iter().find(|e| e.name == "uses-sdk") {
        r.set("min_sdk", s.attr("minSdkVersion").unwrap_or("?"));
        r.set("target_sdk", s.attr("targetSdkVersion").unwrap_or("?"));
    }
    let perms: Vec<&str> = els
        .iter()
        .filter(|e| e.name == "uses-permission")
        .filter_map(|e| e.attr("name"))
        .collect();
    r.set("permissions", perms.join(", "));
    for (short, sev) in DANGEROUS {
        if let Some(p) = perms.iter().find(|p| p.ends_with(short)) {
            r.add(
                Finding::new(
                    "permission",
                    format!("Declares {short}"),
                    *sev,
                    Confidence::High,
                )
                .with_evidence(Evidence::text("AndroidManifest.xml", p))
                .limited("a declared permission is not proof it is granted or used"),
            );
        }
    }
    app_flags(r, els);
    components(r, els);
}

fn app_flags(r: &mut Report, els: &[Element]) {
    let Some(app) = els.iter().find(|e| e.name == "application") else {
        return;
    };
    for (attr, bad, sev) in [
        ("debuggable", "true", Severity::High),
        ("usesCleartextTraffic", "true", Severity::Medium),
        ("allowBackup", "true", Severity::Low),
    ] {
        if app.attr(attr) == Some(bad) {
            r.add(
                Finding::new(
                    "manifest",
                    format!("android:{attr}=true"),
                    sev,
                    Confidence::High,
                )
                .with_evidence(Evidence::text(
                    "AndroidManifest.xml <application>",
                    &format!("{attr}={bad}"),
                )),
            );
        }
    }
}

fn components(r: &mut Report, els: &[Element]) {
    for (i, e) in els.iter().enumerate() {
        if ![
            "activity",
            "activity-alias",
            "service",
            "receiver",
            "provider",
        ]
        .contains(&e.name.as_str())
        {
            continue;
        }
        let name = e.attr("name").unwrap_or("?");
        let has_filter = els[i + 1..]
            .iter()
            .take_while(|n| n.depth > e.depth)
            .any(|n| n.name == "intent-filter");
        let exported = e.attr("exported").map_or(has_filter, |v| v == "true");
        r.push_entry(format!(
            "{} {name}{}",
            e.name,
            if exported { " [exported]" } else { "" }
        ));
        if exported
            && e.attr("permission").is_none()
            && e.name != "activity"
            && e.name != "activity-alias"
        {
            r.add(Finding::new("component", format!("Exported {} without permission", e.name), Severity::Medium, Confidence::Medium)
                .with_evidence(Evidence::text("AndroidManifest.xml", name))
                .limited("exported by manifest rules; whether the code validates callers is not assessed"));
        }
    }
}

fn dex_report<R: Read + std::io::Seek>(r: &mut Report, zip: &mut ZipArchive<R>, budget: &mut u64) {
    let names: Vec<String> = (0..zip.len())
        .filter_map(|i| zip.by_index_raw(i).ok().map(|f| name_of(&f)))
        .filter(|n| n.starts_with("classes") && n.ends_with(".dex") && !n.contains('/'))
        .collect();
    let mut total = 0u32;
    for name in names {
        let Ok(bytes) = read_member(zip, &name, budget) else {
            continue;
        };
        let Ok(dx) = dex::parse(&bytes, caps::MAX_ENTRIES, caps::MAX_STRINGS) else {
            continue;
        };
        total += dx.class_count;
        for c in &dx.classes {
            r.push_entry(format!("class {c}"));
        }
        for (off, s) in dx.strings {
            if r.strings.len() < caps::MAX_STRINGS {
                r.strings.push(StringHit {
                    offset: off,
                    text: format!("[{name}] {s}"),
                    encoding: "dex".into(),
                });
            }
        }
        r.set(&format!("{name}_methods"), dx.methods);
    }
    r.set("classes_total", total);
}
