//! Tier-2 language-server detection: known-server registry first, then heuristics over
//! bundled executables. Never runs extension JS and never uses IDE-supplied JS.

use crate::manifest::Manifest;
use crate::registry::{KnownServer, Registry};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub struct LaunchSpec {
    pub command: String,
    pub args: Vec<String>,
    /// "bundled" | "path" | "node" | "heuristic"
    pub source: String,
}

impl LaunchSpec {
    pub fn display(&self) -> String {
        std::iter::once(self.command.as_str())
            .chain(self.args.iter().map(String::as_str))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Detection {
    Ready(LaunchSpec),
    /// Node-based server found in the extension, but no `node` on this machine.
    NeedsNode,
    /// Known server whose binary is neither bundled nor on PATH.
    NotInstalled(String),
    NoServer(String),
}

impl Detection {
    pub fn label(&self) -> String {
        match self {
            Detection::Ready(s) if s.source == "node" => "server: ready (needs Node)".into(),
            Detection::Ready(_) => "server: ready".into(),
            Detection::NeedsNode => "server: needs Node".into(),
            Detection::NotInstalled(w) => format!("server: not installed ({w})"),
            Detection::NoServer(_) => "no server".into(),
        }
    }
}

pub type Which<'a> = &'a dyn Fn(&str) -> Option<PathBuf>;

pub fn detect(ext_dir: &Path, m: &Manifest, reg: &Registry, which: Which) -> Detection {
    match reg.get(&m.id()) {
        Some(k) => detect_known(ext_dir, k, which),
        None => heuristic(ext_dir, m),
    }
}

fn detect_known(dir: &Path, k: &KnownServer, which: Which) -> Detection {
    for rel in &k.bundled {
        if let Some(exe) = inside(dir, &exe_name(rel)).filter(|p| is_executable(p)) {
            return Detection::Ready(spec(exe, &k.args, "bundled"));
        }
    }
    for name in &k.path {
        if let Some(exe) = which(name) {
            return Detection::Ready(spec(exe, &k.args, "path"));
        }
    }
    if let Some(script) = &k.node_script {
        if let Some(js) = inside(dir, script).filter(|p| p.is_file()) {
            let Some(node) = which("node") else { return Detection::NeedsNode };
            let mut args = vec![js.to_string_lossy().into_owned()];
            args.extend(k.node_args.iter().cloned());
            return Detection::Ready(LaunchSpec { command: node.to_string_lossy().into_owned(), args, source: "node".into() });
        }
    }
    let want = k.path.first().or(k.bundled.first()).cloned().unwrap_or_default();
    Detection::NotInstalled(want)
}

fn spec(exe: PathBuf, args: &[String], source: &str) -> LaunchSpec {
    LaunchSpec { command: exe.to_string_lossy().into_owned(), args: args.to_vec(), source: source.into() }
}

fn exe_name(rel: &str) -> String {
    if cfg!(windows) && !rel.ends_with(".exe") { format!("{rel}.exe") } else { rel.to_string() }
}

/// `dir/rel`, only if it resolves to somewhere inside `dir` (no symlink or `..` escape).
fn inside(dir: &Path, rel: &str) -> Option<PathBuf> {
    let p = dir.join(rel).canonicalize().ok()?;
    p.starts_with(dir.canonicalize().ok()?).then_some(p)
}

fn is_executable(p: &Path) -> bool {
    if !p.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(p).is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        p.extension().is_some_and(|e| e == "exe")
    }
}

/// Native executable for this OS, judged by magic bytes (Mach-O / ELF / PE).
fn is_native_binary(p: &Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 4];
    if std::fs::File::open(p).and_then(|mut f| f.read_exact(&mut head)).is_err() {
        return false;
    }
    match std::env::consts::OS {
        "macos" => matches!(head, [0xcf, 0xfa, 0xed, 0xfe] | [0xce, 0xfa, 0xed, 0xfe] | [0xca, 0xfe, 0xba, 0xbe]),
        "windows" => head[..2] == *b"MZ",
        _ => head == [0x7f, b'E', b'L', b'F'],
    }
}

fn heuristic(dir: &Path, m: &Manifest) -> Detection {
    let mut found = Vec::new();
    for sub in ["server", "bin"] {
        scan(&dir.join(sub), 3, &mut found);
    }
    let key = m.name.to_lowercase();
    let best = found
        .iter()
        .find(|p| stem(p).contains(&key) || key.contains(&stem(p)))
        .or_else(|| (found.len() == 1).then(|| &found[0]));
    if let Some(p) = best {
        return Detection::Ready(spec(p.clone(), &[], "heuristic"));
    }
    let uses_lsp = ["dependencies", "devDependencies"]
        .iter()
        .any(|k| m.raw.get(k).and_then(|d| d.get("vscode-languageclient")).is_some());
    let why = if uses_lsp {
        "language client without a bundled native server; needs .rs-vsix port"
    } else {
        "no tier-2 server; needs .rs-vsix port"
    };
    Detection::NoServer(why.into())
}

fn stem(p: &Path) -> String {
    p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default()
}

fn scan(dir: &Path, depth: u8, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten().take(500) {
        let p = e.path();
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_dir() && depth > 0 {
            scan(&p, depth - 1, out);
        } else if ft.is_file() && is_executable(&p) && is_native_binary(&p) {
            out.push(p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(name: &str, publisher: &str) -> Manifest {
        Manifest::parse(&format!(r#"{{"name":"{name}","publisher":"{publisher}"}}"#)).unwrap()
    }

    fn write_exe(p: &Path, magic: &[u8]) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, magic).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    fn none(_: &str) -> Option<PathBuf> {
        None
    }

    #[test]
    fn known_bundled_wins_over_path() {
        let d = tempfile::tempdir().unwrap();
        write_exe(&d.path().join("server/rust-analyzer"), b"x");
        let r = detect(d.path(), &manifest("rust-analyzer", "rust-lang"), &Registry::builtin(), &|_| Some("/usr/bin/x".into()));
        let Detection::Ready(s) = r else { panic!("{r:?}") };
        assert_eq!(s.source, "bundled");
    }

    #[test]
    fn node_servers_need_node() {
        let d = tempfile::tempdir().unwrap();
        let js = d.path().join("server/dist/node/jsonServerMain.js");
        std::fs::create_dir_all(js.parent().unwrap()).unwrap();
        std::fs::write(&js, "//").unwrap();
        let m = manifest("json-language-features", "vscode");
        assert_eq!(detect(d.path(), &m, &Registry::builtin(), &none), Detection::NeedsNode);
        let r = detect(d.path(), &m, &Registry::builtin(), &|n| (n == "node").then(|| "/usr/bin/node".into()));
        let Detection::Ready(s) = r else { panic!("{r:?}") };
        assert_eq!((s.source.as_str(), s.args.last().map(String::as_str)), ("node", Some("--stdio")));
    }

    #[test]
    fn unknown_without_server_is_reported() {
        let d = tempfile::tempdir().unwrap();
        let r = detect(d.path(), &manifest("whatever", "someone"), &Registry::builtin(), &none);
        assert_eq!(r.label(), "no server");
        assert!(matches!(r, Detection::NoServer(m) if m.contains(".rs-vsix")));
    }

    #[test]
    fn heuristic_finds_platform_binary_only() {
        let d = tempfile::tempdir().unwrap();
        let magic: &[u8] = match std::env::consts::OS {
            "macos" => &[0xcf, 0xfa, 0xed, 0xfe, 0],
            "windows" => b"MZ\0\0",
            _ => &[0x7f, b'E', b'L', b'F'],
        };
        write_exe(&d.path().join("bin/foo-ls"), magic);
        write_exe(&d.path().join("bin/script.sh"), b"#!/bin/sh");
        let r = detect(d.path(), &manifest("foo", "x"), &Registry::default(), &none);
        let Detection::Ready(s) = r else { panic!("{r:?}") };
        assert_eq!(s.source, "heuristic");
    }
}
