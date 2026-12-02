//! Offline end-to-end: recorded Open VSX JSON + a tiny fake `.vsix`. No network.

use openvsx::api::Client;
use openvsx::http::{copy_capped, Http};
use openvsx::install::{install, InstallOpts};
use openvsx::installed::{approved_servers, load_all};
use openvsx::registry::Registry;
use openvsx::server::Detection;
use openvsx::store::Store;
use openvsx::{Error, Result};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Write;

struct Fake(HashMap<String, Vec<u8>>);

impl Http for Fake {
    fn get(&self, url: &str, cap: u64) -> Result<Vec<u8>> {
        let b = self.0.get(url).ok_or_else(|| Error::Http(format!("404 {url}")))?;
        if b.len() as u64 > cap { Err(Error::TooLarge(cap)) } else { Ok(b.clone()) }
    }
    fn download(&self, url: &str, cap: u64, out: &mut dyn Write) -> Result<u64> {
        let b = self.0.get(url).ok_or_else(|| Error::Http(format!("404 {url}")))?;
        copy_capped(&b[..], out, cap)
    }
}

fn fake_vsix() -> Vec<u8> {
    let mut buf = std::io::Cursor::new(Vec::new());
    let mut w = zip::ZipWriter::new(&mut buf);
    let plain = zip::write::SimpleFileOptions::default();
    let exe = plain.unix_permissions(0o4755);
    let mut put = |n: &str, o, body: &[u8]| {
        w.start_file(n, o).unwrap();
        w.write_all(body).unwrap();
    };
    put("extension/package.json", plain, br#"{"name":"fake-ls","publisher":"Acme","version":"1.0.0",
        "contributes":{"languages":[{"id":"fake","extensions":[".fk"],"configuration":"./lc.json"}],
        "themes":[{"id":"moon","label":"Moon","uiTheme":"vs-dark","path":"./themes/moon.json"}],
        "snippets":[{"path":"./shared.code-snippets"}]}}"#);
    put("extension/shared.code-snippets", plain, br#"{
        // JSONC and multiple prefixes
        "Widget": {"scope": "fake, rust", "prefix": ["widget", "wdg"],
            "body": ["Widget(", "  ${1:child}", ")$0"],},
        "Global": {"prefix": "todo", "body": "TODO: $0"},
    }"#);
    put("extension/base.json", plain, br##"{"colors":{"editor.background":"#111","sideBar.background":"#1234"}}"##);
    put("extension/themes/moon.json", plain, br##"{
        // inherit relative to this file
        "include":"../base.json",
        "colors":{"editor.background":"#212223"},
        "tokenColors":[{"scope":["keyword","storage.type"],"settings":{"foreground":"#ABC"}},],
        "semanticTokenColors":{"type":{"foreground":"#103060FF"}},
    }"##);
    put("extension/lc.json", plain, b"{ // c\n \"comments\": {\"lineComment\": \"#\"}, }");
    put("extension/server/fake-ls", exe, b"\xcf\xfa\xed\xfe\x00\x00\x00\x00");
    put("extension/../escape.txt", plain, b"x");
    w.finish().unwrap();
    buf.into_inner()
}

fn hex(b: &[u8]) -> String {
    Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}

fn registry_for(vsix: &[u8], sha: &str, size: u64) -> HashMap<String, Vec<u8>> {
    let b = "https://open-vsx.org/api/acme/fake-ls";
    let root = format!(
        r#"{{"namespace":"acme","name":"fake-ls","version":"1.0.0","targetPlatform":"universal",
        "downloads":{{"universal":"{b}/1.0.0/file/x.vsix","linux-riscv":"https://x/y"}},"downloadSizes":{{"universal":{size}}}}}"#
    );
    let pm = format!(
        r#"{{"namespace":"acme","name":"fake-ls","version":"1.0.0","files":{{"download":"{b}/1.0.0/file/x.vsix","sha256":"{b}/1.0.0/file/x.sha256"}}}}"#
    );
    HashMap::from([
        (b.to_string(), root.into_bytes()),
        (format!("{b}/universal/1.0.0"), pm.into_bytes()),
        (format!("{b}/1.0.0/file/x.vsix"), vsix.to_vec()),
        (format!("{b}/1.0.0/file/x.sha256"), format!("{sha}  x.vsix\n").into_bytes()),
    ])
}

#[test]
fn install_verifies_extracts_and_gates_launch() {
    let vsix = fake_vsix();
    let c = Client::new(Fake(registry_for(&vsix, &hex(&vsix), vsix.len() as u64)));
    let cache = tempfile::tempdir().unwrap();
    let e = install(&c, cache.path(), "acme.fake-ls", &InstallOpts { host: "darwin-arm64".into(), ..Default::default() }).unwrap();
    assert_eq!((e.platform.as_str(), e.publisher.as_str()), ("universal", "Acme"));
    assert!(!cache.path().join("escape.txt").exists());
    let themes = openvsx::themes::installed_themes(cache.path());
    assert_eq!(themes[0].key, "vsix/acme.fake-ls/moon");
    let theme = themes[0].load().unwrap();
    assert_eq!(theme.workbench["editor.background"], 0x212223ff);
    assert_eq!(theme.workbench["sideBar.background"], 0x11223344);
    assert_eq!(theme.syntax["keyword"], 0xaabbccff);
    assert_eq!(theme.semantic["type"], 0x103060ff);

    let none = |_: &str| None;
    let loaded = load_all(cache.path(), &Registry::default(), &none);
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].language_configs[0].1.line_comment.as_deref(), Some("#"));
    let Detection::Ready(spec) = &loaded[0].detection else { panic!("{:?}", loaded[0].detection) };
    assert_eq!(loaded[0].status(), "server: awaiting your approval");
    assert!(approved_servers(&loaded).is_empty(), "nothing launches before the user confirms");

    let mut store = Store::load(cache.path());
    store.approve("acme.fake-ls", &spec.display()).unwrap();
    store.save(cache.path()).unwrap();
    let loaded = load_all(cache.path(), &Registry::default(), &none);
    assert_eq!(approved_servers(&loaded)[0].0, "fake");
    let mut store = Store::load(cache.path());
    store.set_enabled("acme.fake-ls", false).unwrap();
    store.save(cache.path()).unwrap();
    assert!(approved_servers(&load_all(cache.path(), &Registry::default(), &none)).is_empty());
    assert!(openvsx::themes::installed_themes(cache.path()).is_empty());
}

#[test]
fn sha_mismatch_and_size_cap_are_refused() {
    let vsix = fake_vsix();
    let cache = tempfile::tempdir().unwrap();
    let bad = Client::new(Fake(registry_for(&vsix, &"0".repeat(64), vsix.len() as u64)));
    let r = install(&bad, cache.path(), "acme.fake-ls", &InstallOpts::default());
    assert!(matches!(r, Err(Error::Integrity(_))), "{r:?}");
    assert!(std::fs::read_dir(cache.path()).unwrap().next().is_none(), "nothing left behind");

    let ok = Client::new(Fake(registry_for(&vsix, &hex(&vsix), vsix.len() as u64)));
    let small = InstallOpts { max_bytes: 10, ..Default::default() };
    assert!(matches!(install(&ok, cache.path(), "acme.fake-ls", &small), Err(Error::TooLarge(_))));
}

#[test]
fn installed_snippets_follow_enable_disable_and_uninstall() {
    let vsix = fake_vsix();
    let client = Client::new(Fake(registry_for(&vsix, &hex(&vsix), vsix.len() as u64)));
    let cache = tempfile::tempdir().unwrap();
    let root = cache.path();
    install(&client, root, "acme.fake-ls", &InstallOpts::default()).unwrap();

    let mut store = Store::load(root);
    let active = || openvsx::installed::enabled_manifests(root);
    let installed = active();
    let (_, dir, manifest) = &installed[0];
    let snippets = openvsx::snippets::load(dir, &manifest.snippets[0]).unwrap();
    let widget = snippets.iter().find(|item| item.prefixes[0] == "widget").unwrap();
    assert_eq!(widget.languages, ["fake", "rust"]);
    assert_eq!(widget.prefixes, ["widget", "wdg"]);
    assert_eq!(widget.body, "Widget(\n  ${1:child}\n)$0");
    assert!(snippets.iter().any(|item| item.languages.is_empty() && item.prefixes == ["todo"]));

    store.set_enabled("acme.fake-ls", false).unwrap();
    store.save(root).unwrap();
    assert!(active().is_empty());
    store.set_enabled("acme.fake-ls", true).unwrap();
    store.save(root).unwrap();
    assert_eq!(active().len(), 1);
    store.uninstall(root, "acme.fake-ls").unwrap();
    assert!(active().is_empty());
}

#[test]
fn recorded_rust_analyzer_resolves_darwin_arm64_then_fails_integrity() {
    let m = include_str!("fixtures/ra_root.json");
    let pm = include_str!("fixtures/ra_darwin_arm64.json");
    let b = "https://open-vsx.org/api/rust-lang/rust-analyzer";
    let dl = "https://open-vsx.org/api/rust-lang/rust-analyzer/darwin-arm64/0.4.3139/file/rust-lang.rust-analyzer-0.4.3139@darwin-arm64";
    let net = HashMap::from([
        (b.to_string(), m.as_bytes().to_vec()),
        (format!("{b}/darwin-arm64/0.4.3139"), pm.as_bytes().to_vec()),
        (format!("{dl}.sha256"), b"0e2532e4bca3cc3cc09e4b2e7b3a06e54d689ec3028fff83d72da27320ce0247\n".to_vec()),
        (format!("{dl}.vsix"), b"not the real file".to_vec()),
    ]);
    let cache = tempfile::tempdir().unwrap();
    let opts = InstallOpts { host: "darwin-arm64".into(), ..Default::default() };
    let r = install(&Client::new(Fake(net)), cache.path(), "rust-lang.rust-analyzer", &opts);
    assert!(matches!(r, Err(Error::Integrity(ref m)) if m.contains("mismatch")), "{r:?}");
}
