//! Analyzer tests over fixtures generated in-test.

use crate::fixtures;
use crate::model::{Report, Severity, TargetKind};
use crate::{analyze_cached, analyze_file};
use std::path::PathBuf;

fn run(name: &str, bytes: &[u8]) -> (tempfile::TempDir, Report) {
    let dir = tempfile::tempdir().unwrap();
    let p: PathBuf = dir.path().join(name);
    std::fs::write(&p, bytes).unwrap();
    let r = analyze_file(&p).unwrap_or_else(|e| panic!("{name}: {e}"));
    (dir, r)
}

fn has(r: &Report, needle: &str) -> bool {
    r.findings.iter().any(|f| f.title.contains(needle))
}

#[test]
fn pe_imports_sections_and_indicators() {
    let (_d, r) = run("a.exe", &fixtures::pe_injector());
    assert_eq!(r.kind, TargetKind::Pe);
    assert_eq!(r.overview["machine"], "x86_64");
    assert!(r
        .imports
        .iter()
        .any(|i| i.library == "kernel32.dll" && i.name == "CreateRemoteThread"));
    assert_eq!(r.sections[0].name, ".text");
    assert!(has(&r, "Process injection"), "{:?}", r.findings);
    assert!(has(&r, "Writable and executable"));
    assert!(has(&r, "Embedded URL") && has(&r, "Autorun registry key"));
    let inj = r
        .findings
        .iter()
        .find(|f| f.title.contains("Process injection"))
        .unwrap();
    assert!(!inj.evidence.is_empty() && !inj.limitations.is_empty());
    assert_eq!(r.sha256.len(), 64);
}

#[test]
fn elf_symbols_hardening_and_strings() {
    let (_d, r) = run("a.out", &fixtures::elf());
    assert_eq!(r.kind, TargetKind::Elf);
    assert_eq!(r.overview["machine"], "x86_64");
    assert!(r
        .functions
        .iter()
        .any(|f| f.name == "main" && f.address == 0x401000));
    assert!(r.sections.iter().any(|s| s.name == ".text"));
    assert_eq!(r.overview["nx_stack"], "false");
    assert!(has(&r, "Exploit mitigations absent"));
    let s = r
        .strings
        .iter()
        .find(|s| s.text.contains("http://c2.example"))
        .unwrap();
    assert_eq!(s.offset, 0xb0 + 5);
    assert!(has(&r, "Embedded URL"));
}

#[test]
fn macho_header_only() {
    let (_d, r) = run("a.macho", &fixtures::macho());
    assert_eq!(r.kind, TargetKind::MachO);
    assert_eq!(r.overview["cpu"], "arm64");
}

#[test]
fn dotnet_metadata_types_methods_pinvoke() {
    let (_d, r) = run("a.dll", &fixtures::dotnet());
    assert_eq!(r.kind, TargetKind::DotNet);
    assert_eq!(r.overview["clr_runtime"], "v4.0.30319");
    assert!(r.entries.iter().any(|e| e == "type Evil.Ns.Dropper"));
    assert!(r
        .functions
        .iter()
        .any(|f| f.name == "Evil.Ns.Dropper::Run" && f.address == 0x2050));
    assert!(r
        .entries
        .iter()
        .any(|e| e == "pinvoke kernel32!VirtualAllocEx"));
    assert!(r.imports.iter().any(|i| i.name == "mscorlib"));
    assert!(has(&r, "Dynamic assembly loading"));
}

#[test]
fn asar_electron_boundaries() {
    let main = "const {app, BrowserWindow, ipcMain, shell} = require('electron');\nconst cp = require('child_process');\n\
        new BrowserWindow({webPreferences: {preload: 'pre.js', nodeIntegration: true, contextIsolation: false}});\n\
        ipcMain.handle('run:cmd', (e, c) => cp.exec(c));\n";
    let pre = "const {contextBridge, ipcRenderer} = require('electron');\ncontextBridge.exposeInMainWorld('api', {run: c => ipcRenderer.invoke('run:cmd', c)});\n";
    let asar = crate::asar::build(&[
        (
            "package.json",
            "{\"name\":\"demo\",\"version\":\"1.2.3\",\"main\":\"main.js\"}",
        ),
        ("main.js", main),
        ("pre.js", pre),
    ]);
    let (_d, r) = run("app.asar", &asar);
    assert_eq!(r.kind, TargetKind::Electron);
    assert_eq!(r.overview["name"], "demo");
    assert_eq!(r.overview["entry_point"], "main.js");
    assert!(r.overview["external_modules"].contains("child_process"));
    assert!(
        r.overview["ipc_channels"].contains("ipc-main:run:cmd")
            && r.overview["ipc_channels"].contains("ipc-renderer:run:cmd")
    );
    assert!(has(&r, "nodeIntegration enabled") && has(&r, "contextIsolation disabled"));
    let b = r
        .findings
        .iter()
        .find(|f| f.title.starts_with("contextBridge"))
        .unwrap();
    assert_eq!(b.evidence[0].source, "asar:/pre.js");
    assert!(b.evidence[0].snippet.contains("exposeInMainWorld"));
}

#[test]
fn apk_manifest_permissions_components_dex() {
    let (_d, r) = run("a.apk", &fixtures::apk());
    assert_eq!(r.kind, TargetKind::Apk);
    assert_eq!(r.overview["package"], "com.example.evil");
    assert!(r.overview["permissions"].contains("SEND_SMS"));
    assert!(has(&r, "SEND_SMS") && has(&r, "debuggable") && has(&r, "Exported service"));
    assert!(r.entries.iter().any(|e| e == "class com.example.evil.Spy"));
    assert!(r
        .entries
        .iter()
        .any(|e| e.starts_with("service com.example.evil.Spy [exported]")));
    assert!(r
        .entries
        .iter()
        .any(|e| e.starts_with("lib/arm64-v8a/libx.so")));
    assert_eq!(r.overview["classes_total"], "2");
}

#[test]
fn zip_without_manifest_is_not_an_apk() {
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    w.start_file("a.txt", zip::write::SimpleFileOptions::default())
        .unwrap();
    let bytes = w.finish().unwrap().into_inner();
    let (_d, r) = run("x.zip", &bytes);
    assert_eq!(r.kind, TargetKind::Firmware);
}

#[test]
fn firmware_signatures_and_key() {
    let (_d, r) = run("fw.bin", &fixtures::firmware());
    assert_eq!(r.kind, TargetKind::Firmware);
    assert!(has(&r, "gzip stream at 0x100") && has(&r, "squashfs filesystem (LE) at 0x400"));
    let k = r
        .findings
        .iter()
        .find(|f| f.title.contains("RSA private key"))
        .unwrap();
    assert_eq!(k.severity, Severity::High);
    assert_eq!(k.evidence[0].offset, Some(0x800));
}

#[test]
fn malformed_inputs_never_panic() {
    let mut cases: Vec<Vec<u8>> = vec![
        vec![],
        b"MZ".to_vec(),
        b"\x7fELF".to_vec(),
        vec![0xcf, 0xfa, 0xed, 0xfe, 0, 0, 0],
        b"PK\x03\x04".to_vec(),
    ];
    for full in [
        fixtures::pe_injector(),
        fixtures::elf(),
        fixtures::dotnet(),
        fixtures::apk(),
        crate::asar::build(&[("package.json", "{}")]),
    ] {
        for cut in [3, 17, full.len() / 3, full.len() / 2, full.len() - 1] {
            cases.push(full[..cut.min(full.len())].to_vec());
        }
        let mut flipped = full.clone();
        for i in (0..flipped.len()).step_by(7) {
            flipped[i] ^= 0xa5;
        }
        cases.push(flipped);
    }
    let dir = tempfile::tempdir().unwrap();
    for (i, c) in cases.iter().enumerate() {
        let p = dir.path().join(format!("m{i}"));
        std::fs::write(&p, c).unwrap();
        let _ = analyze_file(&p); // Ok or Err, but no panic
    }
}

#[test]
fn directories_and_missing_files_are_errors_and_cache_works() {
    let dir = tempfile::tempdir().unwrap();
    assert!(analyze_file(dir.path()).is_err());
    assert!(analyze_file(&dir.path().join("nope")).is_err());
    let p = dir.path().join("a.out");
    std::fs::write(&p, fixtures::elf()).unwrap();
    let a = analyze_cached(&p).unwrap();
    let b = analyze_cached(&p).unwrap();
    assert!(std::sync::Arc::ptr_eq(&a, &b));
}

#[test]
fn render_views_are_capped_and_filtered() {
    let (_d, r) = run("a.exe", &fixtures::pe_injector());
    assert!(crate::render::overview(&r).contains("x86_64"));
    assert!(crate::render::imports(&r, "remote").contains("CreateRemoteThread"));
    assert!(!crate::render::imports(&r, "remote").contains("VirtualAllocEx"));
    assert!(crate::render::strings(&r, "evil", 5).contains("evil.example"));
    assert!(crate::render::findings(&r, "injection").contains("Process injection"));
    assert!(crate::render::overview(&r).len() <= crate::render::MAX_OUT + 40);
}
