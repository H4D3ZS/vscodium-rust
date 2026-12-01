//! Package, approval and build flow through `ExtensionManager`.

use std::path::{Path, PathBuf};

use ext_host::{pack, Approvals, Builder, ExtensionManager, HostConfig, ProcConfig, Services, Status};

struct Fx {
    tmp: tempfile::TempDir,
}

impl Fx {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(tmp.path().join("ws")).unwrap();
        Self { tmp }
    }

    fn ws(&self) -> PathBuf {
        self.tmp.path().join("ws")
    }

    fn manager(&self, workspace: bool) -> ExtensionManager {
        let sdk = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut builder = Builder::new(self.tmp.path().join("cache"), sdk);
        builder.offline = true;
        let cfg = HostConfig {
            services: Services { workspace_root: Some(self.ws()), ..Services::default() },
            approvals: Approvals::new(self.tmp.path().join("approvals.json")),
            builder,
            proc: ProcConfig { allow_unsandboxed: false, ..ProcConfig::default() },
        };
        ExtensionManager::new(cfg, self.tmp.path().join("ext"), workspace.then(|| self.ws()))
    }

    /// A minimal source dir (never built in these tests) with a manifest.
    fn source(&self, parent: &Path, id: &str) -> PathBuf {
        let dir = parent.join(id);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("Cargo.toml"), "[package]\nname = \"x\"\nversion = \"0.1.0\"\n").unwrap();
        std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
        std::fs::write(
            dir.join("extension.toml"),
            format!("id = \"{id}\"\nversion = \"1\"\npublisher = \"t\"\nbin = \"x\"\nsha256 = \"{}\"\ncapabilities = [\"workspace-write\"]\n", "0".repeat(64)),
        )
        .unwrap();
        dir
    }

    fn pack(&self, dir: &Path) -> PathBuf {
        let out = self.tmp.path().join(format!("{}.rs-vsix", dir.file_name().unwrap().to_string_lossy()));
        pack(dir, &out).unwrap();
        out
    }
}

#[test]
fn tampered_source_is_refused_at_install_and_at_load() {
    let fx = Fx::new();
    let archive = fx.pack(&fx.source(fx.tmp.path(), "t.one"));
    let mgr = fx.manager(false);
    mgr.install(&archive).unwrap();

    // Edit the installed source: load must refuse it.
    std::fs::write(fx.tmp.path().join("ext/t.one/src/main.rs"), "fn main() { evil() }\n").unwrap();
    mgr.reload();
    match &mgr.entries()[0].status {
        Status::Failed(e) => assert!(e.contains("sha256 mismatch"), "{e}"),
        s => panic!("expected Failed, got {s:?}"),
    }

    // A tampered archive is refused at install: rebuild the zip with a changed manifest hash.
    let bad = fx.tmp.path().join("bad.rs-vsix");
    let src = fx.source(fx.tmp.path(), "t.two");
    ext_host::pack(&src, &bad).unwrap();
    let dir = fx.tmp.path().join("unz");
    ext_host::unpack(&bad, &dir).unwrap();
    std::fs::write(dir.join("src/main.rs"), "fn main() { evil() }\n").unwrap();
    let repacked = fx.tmp.path().join("repacked.rs-vsix");
    // `pack` would recompute the hash, so write the stale manifest back after packing.
    let stale = std::fs::read_to_string(dir.join("extension.toml")).unwrap();
    ext_host::pack(&dir, &repacked).unwrap();
    let out = fx.tmp.path().join("evil");
    ext_host::unpack(&repacked, &out).unwrap();
    std::fs::write(out.join("extension.toml"), stale).unwrap();
    assert!(ext_host::verify(&out).unwrap_err().contains("sha256 mismatch"));
}

#[test]
fn installed_extension_needs_approval_before_anything_is_built() {
    let fx = Fx::new();
    let mgr = fx.manager(false);
    mgr.install(&fx.pack(&fx.source(fx.tmp.path(), "t.three"))).unwrap();
    mgr.reload();
    let e = &mgr.entries()[0];
    assert_eq!(e.status, Status::NeedsApproval);
    assert_eq!(e.pending.len(), 1);
    assert!(!fx.tmp.path().join("cache").exists(), "nothing may be built before approval");
}

#[test]
fn workspace_extension_needs_approval() {
    let fx = Fx::new();
    let ws_ext = fx.ws().join(".vscodium/extensions");
    let dir = fx.source(&ws_ext, "t.ws");
    ext_host::pack(&dir, &fx.tmp.path().join("p.rs-vsix")).unwrap(); // fixes the hash in a copy
    let packed = fx.tmp.path().join("unpacked");
    ext_host::unpack(&fx.tmp.path().join("p.rs-vsix"), &packed).unwrap();
    std::fs::copy(packed.join("extension.toml"), dir.join("extension.toml")).unwrap();
    let mgr = fx.manager(true);
    mgr.reload();
    let e = &mgr.entries()[0];
    assert!(e.workspace);
    assert_eq!(e.status, Status::NeedsApproval);
    assert!(!fx.tmp.path().join("cache").exists());
}

/// Pack the real example, install, approve, build with the user's cargo, run it.
#[test]
fn example_extension_builds_and_runs_end_to_end() {
    let fx = Fx::new();
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/hello-extension-rs");
    let mgr = fx.manager(false);
    mgr.install(&fx.pack(&example)).unwrap();
    mgr.reload();
    assert_eq!(mgr.entries()[0].status, Status::NeedsApproval);
    // The sandbox is unavailable on some platforms; the user then has to allow it too.
    mgr.approve("example.hello").unwrap();
    if mgr.entries()[0].status == Status::NeedsUnsandboxedApproval {
        mgr.allow_unsandboxed("example.hello").unwrap();
    }
    let e = mgr.entries();
    assert_eq!(e[0].status, Status::Running, "{:?}", e[0].status);
    assert_eq!(mgr.commands()[0].1.id, "hello.say");
    assert_eq!(mgr.status_items()[0].1.text, "Hello");
    mgr.run_command("example.hello", "hello.say").unwrap();
    assert_eq!(mgr.drain_notifications()[0].1.message, "Hello from a native extension");
}
