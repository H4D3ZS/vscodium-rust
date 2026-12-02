//! SHOWCASE (needs network): install a language extension from Open VSX into a scratch
//! extension cache, approve its server, then drive it through the engine's own LSP path
//! (`LspManager::ensure_client` -> `NativeLspClient`). Run with
//! `cargo test --test openvsx_lsp -- --ignored --nocapture --test-threads=1`.
//! `VSX_DEMO_CACHE=<dir>` keeps the download between runs.

use engine::domain::shell::editor_engine::lsp::LspManager;
use openvsx::api::Client;
use openvsx::http::Reqwest;
use openvsx::install::{install, InstallOpts};
use openvsx::installed::load_all;
use openvsx::store::Store;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

struct Case {
    ext: &'static str,
    lang: &'static str,
    file: &'static str,
    project: &'static [(&'static str, &'static str)],
    src: &'static str,
    /// (row, col) of an identifier use for hover + definition, and the expected def row.
    probe: (usize, usize),
    def_row: usize,
    /// (row, col) right after a partial identifier, and a label that must be offered.
    complete: (usize, usize, &'static str),
    /// Replacement source that must produce a diagnostic.
    broken: &'static str,
    diagnostic: &'static str,
}

fn cache() -> PathBuf {
    let dir = std::env::var_os("VSX_DEMO_CACHE")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join(format!("vsx-demo-{}", std::process::id())));
    std::fs::create_dir_all(&dir).unwrap();
    dir.canonicalize().unwrap()
}

fn wait<T>(secs: u64, mut f: impl FnMut() -> Option<T>) -> Option<T> {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        if let Some(v) = f() {
            return Some(v);
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    None
}

fn run(c: &Case) {
    let cache = cache();
    let client = Client::new(Reqwest::new().unwrap());
    let entry =
        install(&client, &cache, c.ext, &InstallOpts::default()).expect("install from Open VSX");
    println!(
        "[{}] installed {} {} ({}) sha256={}",
        c.ext, entry.publisher, entry.version, entry.platform, entry.sha256
    );

    // The user's confirmation: show publisher/version/command, then approve exactly that command.
    let reg = engine::domain::shell::editor_engine::lsp::ext_servers::registry(&cache);
    let which = engine::domain::shell::editor_engine::lsp::ext_servers::which;
    let loaded = load_all(&cache, &reg, &which);
    let l = loaded.iter().find(|l| l.entry.id == c.ext).unwrap();
    let spec = l.launch_spec().expect("tier-2 server detected").clone();
    println!(
        "[{}] publisher={} version={} command={} status-before={:?}",
        c.ext,
        l.entry.publisher,
        l.entry.version,
        spec.display(),
        l.status()
    );
    let mut store = Store::load(&cache);
    store.approve(c.ext, &spec.display()).unwrap();
    store.save(&cache).unwrap();

    let root = std::env::temp_dir().join(format!("vsx-proj-{}-{}", c.lang, std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let root = {
        std::fs::create_dir_all(&root).unwrap();
        root.canonicalize().unwrap()
    };
    for (name, body) in c.project {
        let p = root.join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, body).unwrap();
    }
    let file = root.join(c.file);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, c.src).unwrap();

    let mut mgr = LspManager::with_extension_cache(root.clone(), &cache);
    let detected = mgr
        .detected_servers
        .iter()
        .find(|server| server.language == c.lang)
        .expect("language server detected");
    assert!(
        Path::new(&detected.command).starts_with(&cache),
        "extension server must come first for {}: {}",
        c.lang,
        detected.command
    );
    let lsp = mgr
        .ensure_client(c.lang)
        .expect("engine started the extension's server");
    lsp.did_open(&file, c.lang, c.src).unwrap();
    assert!(
        wait(120, || lsp.is_ready().then_some(())).is_some(),
        "initialize never completed"
    );

    let hover = wait(90, || {
        lsp.request_hover(&file, c.probe.0, c.probe.1)
            .filter(|h| !h.docs.contains("Workspace loading"))
    })
    .expect("hover");
    println!(
        "[{}] HOVER: title={:?} sig={:?} docs={:?}",
        c.ext,
        hover.title,
        hover.signature,
        hover.docs.chars().take(120).collect::<String>()
    );
    let def = wait(60, || lsp.request_definition(&file, c.probe.0, c.probe.1)).expect("definition");
    println!(
        "[{}] DEFINITION: {}:{}:{} preview={:?}",
        c.ext,
        def.file_path.file_name().unwrap().to_string_lossy(),
        def.row,
        def.col,
        def.preview
    );
    assert_eq!(def.row, c.def_row);
    let items = wait(60, || {
        Some(lsp.request_completions(&file, c.complete.0, c.complete.1))
            .filter(|v| v.iter().any(|i| i.label.starts_with(c.complete.2)))
    })
    .expect("completion containing the expected item");
    let labels: Vec<_> = items.iter().take(8).map(|i| i.label.clone()).collect();
    println!(
        "[{}] COMPLETION: {} items, expected {:?} present, first: {labels:?}",
        c.ext,
        items.len(),
        c.complete.2
    );

    lsp.did_change(&file, c.broken).unwrap();
    let diags = wait(90, || {
        let _ = lsp.pull_diagnostics(&file);
        Some(lsp.get_diagnostics(&file))
            .filter(|items| items.iter().any(|item| item.message.contains(c.diagnostic)))
    })
    .expect("diagnostic from the replacement source");
    println!(
        "[{}] DIAGNOSTIC: {:?}",
        c.ext,
        diags
            .iter()
            .map(|d| (
                d.row,
                d.severity,
                d.message.chars().take(100).collect::<String>()
            ))
            .collect::<Vec<_>>()
    );
    drop(mgr);
    let _ = std::fs::remove_dir_all(Path::new(&root));
}

#[test]
#[ignore = "needs network (open-vsx.org)"]
fn rust_analyzer_from_open_vsx() {
    const SRC: &str = "struct S;\nimpl S {\n    /// Frobs.\n    pub fn frobnicate(&self) -> i32 { 1 }\n}\npub fn caller(s: S) -> i32 { s.frobnicate() }\npub fn more(s: S) -> i32 { s.frob }\n";
    run(&Case {
        ext: "rust-lang.rust-analyzer",
        lang: "rust",
        file: "src/lib.rs",
        project: &[(
            "Cargo.toml",
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        )],
        src: SRC,
        probe: (5, 38),
        def_row: 3,
        complete: (6, 33, "frobnicate"),
        broken: "struct S;\nimpl S {\n    pub fn frobnicate(&self) -> i32 { \"x\" }\n}\n",
        diagnostic: "expected i32",
    });
}

#[test]
#[ignore = "needs network (open-vsx.org)"]
fn sumneko_lua_from_open_vsx() {
    const SRC: &str =
        "local function add(a, b)\n  return a + b\nend\nlocal x = add(1, 2)\nlocal y = ad\n";
    run(&Case {
        ext: "sumneko.lua",
        lang: "lua",
        file: "main.lua",
        project: &[],
        src: SRC,
        probe: (3, 12),
        def_row: 0,
        complete: (4, 12, "add"),
        broken: "local function add(a, b)\n  return a + b\nend\nundefined_thing()\n",
        diagnostic: "undefined_thing",
    });
}
