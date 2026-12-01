//! Controller -> worker -> real adapter -> `DebugState`, when lldb-dap/CodeLLDB is installed.

use super::apply::Effect;
use super::controller::{Cmd, DebugController};
use super::launch::LaunchRequest;
use super::state::DebugState;
use std::time::{Duration, Instant};

const SRC: &str = "fn add(a: i32, b: i32) -> i32 {\n    let sum = a + b;\n    sum\n}\n\nfn main() {\n    let x = 41;\n    let y = add(x, 1);\n    println!(\"result {y}\");\n}\n";

/// Apply messages until `done` holds or 20 s pass.
fn pump(
    c: &DebugController,
    d: &mut DebugState,
    console: &mut Vec<String>,
    done: impl Fn(&DebugState, &[String]) -> bool,
) -> bool {
    let end = Instant::now() + Duration::from_secs(20);
    while Instant::now() < end {
        for m in c.drain() {
            if let Effect::Console(t, _) = d.apply(m) {
                console.push(t);
            }
        }
        if done(d, console) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    false
}

#[test]
fn real_session_drives_debug_state() {
    let dir = std::env::temp_dir().join(format!("dbg-e2e-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("tiny.rs");
    std::fs::write(&src, SRC).unwrap();
    let bin = dir.join("tiny");
    let ok = std::process::Command::new("rustc")
        .args(["-g", "-C", "opt-level=0"])
        .arg(&src)
        .arg("-o")
        .arg(&bin)
        .status()
        .unwrap();
    assert!(ok.success());
    if dap::adapters::AdapterKind::Lldb.resolve(&dir).is_err() {
        eprintln!("SKIPPED: no lldb-dap / codelldb installed");
        return;
    }
    let file = src.to_string_lossy().into_owned();
    let mut d = DebugState::default();
    d.toggle_breakpoint(&file, 2);
    let raw =
        serde_json::json!({"name": "tiny", "type": "lldb", "request": "launch", "program": bin});
    let config = dap::launch_json::LaunchConfig {
        name: "tiny".into(),
        kind: "lldb".into(),
        request: "launch".into(),
        program: Some(bin.to_string_lossy().into_owned()),
        args: vec![],
        cwd: None,
        env: Default::default(),
        pre_launch_task: None,
        raw,
    };
    let req = LaunchRequest {
        workspace: dir.clone(),
        config,
        active_file: None,
        breakpoints: vec![(file.clone(), d.dap_breakpoints(&file))],
    };
    let c = DebugController::spawn(req);
    let mut console = Vec::new();

    assert!(
        pump(&c, &mut d, &mut console, |d, _| d.is_paused()
            && !d.variables.is_empty()),
        "never stopped at breakpoint"
    );
    assert_eq!(d.stopped_line_in(&file), Some(2));
    assert!(d.call_stack[0].name.contains("add"));
    assert!(
        d.variables.iter().any(|v| v.name == "a" && v.value == "41"),
        "locals: {:?}",
        d.variables
    );

    c.send(Cmd::Repl("a + b".into()));
    assert!(
        pump(&c, &mut d, &mut console, |_, c| c
            .iter()
            .any(|l| l.ends_with("= 42"))),
        "no REPL result; console: {console:?}"
    );
    assert!(
        console.iter().any(|l| l.ends_with("= 42")),
        "console: {console:?}"
    );

    c.send(Cmd::Next);
    assert!(
        pump(&c, &mut d, &mut console, |d, _| d
            .stopped_line_in(&file)
            .is_some_and(|l| l > 2)),
        "step did not land"
    );
    c.send(Cmd::Continue);
    assert!(
        pump(&c, &mut d, &mut console, |d, _| !d.is_debugging()),
        "session did not end"
    );
    assert!(
        console.iter().any(|l| l.contains("result 42")),
        "debuggee output missing: {console:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
