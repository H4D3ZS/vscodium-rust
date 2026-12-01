//! Electron apps packaged as `.asar`: package.json, entry points, the module
//! import map, and the preload / contextBridge / IPC trust boundaries.

use crate::analyzer::Analyzer;
use crate::asar::{looks_like_asar, Asar};
use crate::js_scan::{find_all, line_at, specifiers, string_arg};
use crate::model::{Confidence, Evidence, Finding, Report, Severity, TargetKind};
use std::collections::BTreeSet;

pub struct Electron;

const MAX_JS_FILES: usize = 600;
const MAX_JS_TOTAL: usize = 32 * 1024 * 1024;

/// (title, severity, pattern, why it matters)
const RISKY: &[(&str, Severity, &str, &str)] = &[
    (
        "nodeIntegration enabled",
        Severity::High,
        "nodeIntegration: true",
        "renderer content gets Node APIs",
    ),
    (
        "contextIsolation disabled",
        Severity::High,
        "contextIsolation: false",
        "preload and page share one JS world",
    ),
    (
        "webSecurity disabled",
        Severity::High,
        "webSecurity: false",
        "same-origin policy is off",
    ),
    (
        "sandbox disabled",
        Severity::Medium,
        "sandbox: false",
        "renderer is not OS-sandboxed",
    ),
    (
        "remote module enabled",
        Severity::Medium,
        "enableRemoteModule: true",
        "renderer can call main-process objects",
    ),
    (
        "shell.openExternal use",
        Severity::Low,
        "shell.openExternal(",
        "unvalidated URLs can launch protocol handlers",
    ),
    (
        "Remote content loaded in a window",
        Severity::Medium,
        "loadURL(\"http",
        "remote origin gets whatever the window grants",
    ),
];

impl Analyzer for Electron {
    fn name(&self) -> &'static str {
        "electron"
    }
    fn kind(&self) -> TargetKind {
        TargetKind::Electron
    }
    fn detect(&self, data: &[u8]) -> bool {
        looks_like_asar(data)
    }
    fn analyze(&self, path: &str, data: &[u8]) -> Result<Report, String> {
        let asar = Asar::parse(data)?;
        let mut r = Report::new(path, TargetKind::Electron, data.len() as u64);
        r.set("format", "asar");
        r.set("files", asar.entries.len());
        r.truncated |= asar.truncated;
        for e in &asar.entries {
            r.push_entry(format!(
                "{} ({} bytes{})",
                e.path,
                e.size,
                if e.unpacked { ", unpacked" } else { "" }
            ));
        }
        package_json(&mut r, &asar);
        scan_sources(&mut r, &asar);
        r.limitations.push("lexical scan of JavaScript: dynamic requires, minified or eval'd code can hide boundaries".into());
        Ok(r)
    }
}

fn package_json(r: &mut Report, asar: &Asar) {
    let Some(e) = asar.find("package.json") else {
        r.add(Finding::new(
            "electron",
            "No package.json at archive root",
            Severity::Info,
            Confidence::High,
        ));
        return;
    };
    let json: serde_json::Value = asar
        .read(e)
        .and_then(|b| serde_json::from_slice(b).ok())
        .unwrap_or_default();
    for key in ["name", "version", "main"] {
        if let Some(v) = json.get(key).and_then(|v| v.as_str()) {
            r.set(key, v);
        }
    }
    for key in ["dependencies", "devDependencies"] {
        if let Some(m) = json.get(key).and_then(|v| v.as_object()) {
            let names: Vec<&str> = m.keys().map(String::as_str).take(40).collect();
            r.set(key, format!("{}: {}", m.len(), names.join(", ")));
        }
    }
    let main = json
        .get("main")
        .and_then(|v| v.as_str())
        .unwrap_or("index.js")
        .trim_start_matches("./");
    r.set("entry_point", main);
    if asar.find(main).is_none() {
        r.limitations
            .push(format!("entry point {main} is not packed in the archive"));
    }
}

fn scan_sources(r: &mut Report, asar: &Asar) {
    let mut total = 0usize;
    let mut external: BTreeSet<String> = BTreeSet::new();
    let mut ipc: BTreeSet<String> = BTreeSet::new();
    let js = asar.entries.iter().filter(|e| {
        [".js", ".mjs", ".cjs"].iter().any(|x| e.path.ends_with(x))
            && !e.path.contains("node_modules/")
    });
    for e in js.take(MAX_JS_FILES) {
        let Some(bytes) = asar.read(e) else { continue };
        total += bytes.len();
        if total > MAX_JS_TOTAL {
            r.truncated = true;
            break;
        }
        let text = String::from_utf8_lossy(bytes);
        let src = format!("asar:/{}", e.path);
        let mods = specifiers(&text, 64);
        for (_, m) in &mods {
            if !m.starts_with('.') && !m.starts_with('/') {
                external.insert(m.clone());
            }
        }
        if !mods.is_empty() {
            let list: Vec<&str> = mods.iter().map(|(_, m)| m.as_str()).take(12).collect();
            r.push_entry(format!("imports {} -> {}", e.path, list.join(", ")));
        }
        boundary_scan(r, &text, &src, &mut ipc);
        risky_scan(r, &text, &src);
    }
    r.set(
        "external_modules",
        external
            .iter()
            .take(60)
            .cloned()
            .collect::<Vec<_>>()
            .join(", "),
    );
    r.set(
        "ipc_channels",
        ipc.iter().take(60).cloned().collect::<Vec<_>>().join(", "),
    );
    if external.contains("child_process") {
        let f = Finding::new(
            "electron",
            "child_process imported",
            Severity::Medium,
            Confidence::Medium,
        )
        .limited("import shows capability; reachability from untrusted input is not established");
        r.add(f);
    }
}

fn boundary_scan(r: &mut Report, text: &str, src: &str, ipc: &mut BTreeSet<String>) {
    const SITES: &[(&str, &str, &str)] = &[
        (
            "contextBridge.exposeInMainWorld(",
            "contextBridge",
            "exposes API to page",
        ),
        ("ipcMain.handle(", "ipc-main", "main handles invoke"),
        ("ipcMain.on(", "ipc-main", "main listens"),
        ("ipcRenderer.invoke(", "ipc-renderer", "renderer invokes"),
        ("ipcRenderer.send(", "ipc-renderer", "renderer sends"),
        ("preload:", "preload", "window preload script"),
    ];
    for (needle, tag, what) in SITES {
        for pos in find_all(text, needle, 6) {
            let arg = string_arg(text, pos + needle.len()).unwrap_or_default();
            if tag.starts_with("ipc") && !arg.is_empty() {
                ipc.insert(format!("{tag}:{arg}"));
            }
            let f = Finding::new(
                "boundary",
                format!("{tag} {arg}: {what}").replace("  ", " "),
                Severity::Info,
                Confidence::High,
            )
            .with_evidence(Evidence {
                source: src.into(),
                offset: Some(pos as u64),
                snippet: line_at(text, pos),
            })
            .limited("lexical match; call arguments and reachability are not verified");
            r.add(f);
        }
    }
}

fn risky_scan(r: &mut Report, text: &str, src: &str) {
    for (title, sev, pat, why) in RISKY {
        if let Some(pos) = find_all(text, pat, 1).first() {
            let f = Finding::new(
                "electron",
                format!("{title}: {why}"),
                *sev,
                Confidence::Medium,
            )
            .with_evidence(Evidence {
                source: src.into(),
                offset: Some(*pos as u64),
                snippet: line_at(text, *pos),
            })
            .limited("lexical match; the surrounding configuration may differ at runtime");
            r.add(f);
        }
    }
}
