//! Real child processes (the `guest_ok` / `guest_badver` examples) behind the
//! real sandbox, handshake, gate and supervisor.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ext_host::sandbox;
use ext_host::{Call, Capability, ExtensionProcess, Gate, Level, Outputs, ProcConfig, Reply, Services};

fn example(name: &str) -> PathBuf {
    // Standard layout: <target>/debug/deps/<test exe> and <target>/debug/examples/<name>.
    // The cargo fork keeps its target dir elsewhere and links ./target, so try both.
    let exe = std::env::current_exe().unwrap();
    let candidates = exe
        .ancestors()
        .map(|a| a.join("examples").join(name))
        .chain([PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/debug/examples").join(name)]);
    candidates.into_iter().find(|p| p.is_file()).unwrap_or_else(|| panic!("example binary {name} not built"))
}

struct Fx {
    tmp: tempfile::TempDir,
    outputs: Arc<Mutex<Outputs>>,
}

fn setup(bin: &str, caps: &[Capability], cfg: ProcConfig) -> (Fx, ExtensionProcess) {
    let tmp = tempfile::tempdir().unwrap();
    let ws = tmp.path().join("ws");
    std::fs::create_dir_all(&ws).unwrap();
    let outputs = Arc::new(Mutex::new(Outputs::default()));
    let gate = Arc::new(Gate {
        allowed: caps.iter().copied().collect::<BTreeSet<_>>(),
        services: Services { workspace_root: Some(ws), ..Services::default() },
        outputs: outputs.clone(),
    });
    // Platforms without a sandbox need the explicit opt-in; elsewhere it is unused.
    let cfg = ProcConfig { allow_unsandboxed: true, ..cfg };
    (Fx { tmp, outputs }, ExtensionProcess::new(example(bin), gate, cfg, sandbox::platform()))
}

fn run(p: &ExtensionProcess, id: &str) -> Result<Reply, String> {
    p.request(Call::RunCommand { id: id.into() })
}

fn err_text(r: Result<Reply, String>) -> String {
    match r {
        Ok(Reply::Err(e)) | Err(e) => e,
        Ok(other) => panic!("expected an error, got {other:?}"),
    }
}

#[test]
fn handshake_then_command_round_trip() {
    let (fx, p) = setup("guest_ok", &[], ProcConfig::default());
    p.start().unwrap();
    assert_eq!(fx.outputs.lock().unwrap().commands.iter().filter(|c| c.id == "go").count(), 1);
    assert_eq!(fx.outputs.lock().unwrap().status_items[0].text, "ready");
    assert_eq!(run(&p, "go").unwrap(), Reply::Ok);
    let n = fx.outputs.lock().unwrap().notifications.pop_front().unwrap();
    assert_eq!((n.level, n.message.as_str()), (Level::Info, "hello"));
}

#[test]
fn protocol_version_mismatch_is_rejected() {
    let (_fx, p) = setup("guest_badver", &[], ProcConfig::default());
    let e = p.start().unwrap_err();
    assert!(e.contains("version mismatch"), "{e}");
}

#[test]
fn fs_writes_outside_scope_or_without_capability_are_refused() {
    let (fx, p) = setup("guest_ok", &[Capability::WorkspaceWrite], ProcConfig::default());
    p.start().unwrap();
    assert!(err_text(run(&p, "write_escape")).contains("leave the workspace"));
    assert!(!fx.tmp.path().join("escape.txt").exists());
    assert_eq!(run(&p, "write_ok").unwrap(), Reply::Ok);
    assert_eq!(std::fs::read(fx.tmp.path().join("ws/out.txt")).unwrap(), b"hi");

    let (fx, p) = setup("guest_ok", &[], ProcConfig::default());
    p.start().unwrap();
    assert!(err_text(run(&p, "write_ok")).contains("not granted"));
    assert!(!fx.tmp.path().join("ws/out.txt").exists());
}

#[test]
fn network_is_denied_without_capability_and_without_fetcher() {
    let (_fx, p) = setup("guest_ok", &[], ProcConfig::default());
    p.start().unwrap();
    assert!(err_text(run(&p, "http")).contains("not granted"));
    let (_fx, p) = setup("guest_ok", &[Capability::Http], ProcConfig::default());
    p.start().unwrap();
    assert!(err_text(run(&p, "http")).contains("network is disabled"));
}

#[test]
fn crash_restarts_then_disables_after_n_crashes() {
    let cfg = ProcConfig { max_crashes: 2, base_backoff: Duration::from_millis(10), ..ProcConfig::default() };
    let (fx, p) = setup("guest_ok", &[], cfg);
    p.start().unwrap();
    assert!(run(&p, "crash").is_err());
    assert_eq!(p.crashes(), 1);
    std::thread::sleep(Duration::from_millis(50));
    // Restarted and re-activated: the command works again and was re-registered.
    assert_eq!(run(&p, "go").unwrap(), Reply::Ok);
    assert_eq!(fx.outputs.lock().unwrap().commands.iter().filter(|c| c.id == "go").count(), 1);
    assert!(run(&p, "crash").is_err());
    assert_eq!(p.crashes(), 2);
    assert!(p.is_disabled());
    std::thread::sleep(Duration::from_millis(100));
    assert!(err_text(run(&p, "go")).contains("disabled after 2 crashes"));
}

#[test]
fn request_timeout_kills_the_extension() {
    let cfg = ProcConfig { request_timeout: Duration::from_millis(500), ..ProcConfig::default() };
    let (_fx, p) = setup("guest_ok", &[], cfg);
    p.start().unwrap();
    let t = std::time::Instant::now();
    assert!(err_text(run(&p, "hang")).contains("timed out"));
    assert!(t.elapsed() < Duration::from_secs(10));
    assert_eq!(p.crashes(), 1);
}
