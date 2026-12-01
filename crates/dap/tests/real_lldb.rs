//! End-to-end against a real lldb-dap/CodeLLDB when one is installed; otherwise skipped.

use dap::adapters::AdapterKind;
use dap::defaults::request_body;
use dap::launch_json::LaunchConfig;
use dap::subst::SubstContext;
use dap::*;
use std::time::Duration;

const SRC: &str = "fn add(a: i32, b: i32) -> i32 {\n    let sum = a + b;\n    sum\n}\n\nfn main() {\n    let x = 41;\n    let y = add(x, 1);\n    println!(\"result {y}\");\n}\n";

fn wait_stopped(s: &mut Session) -> (String, Option<i64>) {
    for _ in 0..300 {
        match s.next_event(Duration::from_millis(100)) {
            Some(Event::Stopped { reason, thread_id, .. }) => return (reason, thread_id),
            Some(Event::Output { text, .. }) => eprintln!("[debuggee] {}", text.trim_end()),
            Some(Event::Terminated | Event::Closed) => panic!("session ended before stopping"),
            _ => {}
        }
    }
    panic!("never stopped");
}

#[test]
fn debug_tiny_rust_binary() {
    let dir = std::env::temp_dir().join(format!("dap-real-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("tiny.rs");
    std::fs::write(&src, SRC).unwrap();
    let bin = dir.join("tiny");
    let st = std::process::Command::new("rustc").args(["-g", "-C", "opt-level=0"]).arg(&src).arg("-o").arg(&bin).status().unwrap();
    assert!(st.success());

    let resolved = match AdapterKind::Lldb.resolve(&dir) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("SKIPPED real-debug test: {e}");
            return;
        }
    };
    let ctx = SubstContext::new(&dir, None);
    let raw = serde_json::json!({"name": "tiny", "type": "lldb", "request": "launch", "program": bin});
    let cfg = LaunchConfig {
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
    let spec = StartSpec {
        request: "launch".into(),
        config: request_body(&cfg, resolved.flavor, &ctx),
        breakpoints: vec![(src.to_string_lossy().into_owned(), vec![SourceBreakpoint::at(2)])],
    };
    let mut s = Session::start(&*resolved.adapter, &spec).expect("start");
    eprintln!("adapter: {}", s.adapter_name);

    let (reason, tid) = wait_stopped(&mut s);
    eprintln!("stopped: reason={reason} thread={tid:?}");
    assert_eq!(reason, "breakpoint");
    let tid = tid.unwrap_or_else(|| s.threads().unwrap()[0].id);
    let frames = s.stack_trace(tid).unwrap();
    eprintln!("stack: {:?}", frames.iter().map(|f| (&f.name, f.line)).collect::<Vec<_>>());
    assert!(frames[0].name.contains("add"));
    assert_eq!(frames[0].line, 2);

    let scopes = s.scopes(frames[0].id).unwrap();
    let locals = s.variables(scopes[0].variables_reference).unwrap();
    eprintln!("locals: {:?}", locals.iter().map(|v| (&v.name, &v.value)).collect::<Vec<_>>());
    assert!(locals.iter().any(|v| v.name == "a" && v.value == "41"));
    let r = s.evaluate("a + b", Some(frames[0].id), EvalContext::Watch).unwrap();
    eprintln!("eval a + b = {}", r.result);
    assert_eq!(r.result.trim(), "42");

    s.next(tid).unwrap();
    let (reason, _) = wait_stopped(&mut s);
    let line = s.stack_trace(tid).unwrap()[0].line;
    eprintln!("after step over: reason={reason} line={line}");
    // `sum` on line 3 is a bare load that rustc folds into the closing brace.
    assert_eq!((reason.as_str(), line), ("step", 4));

    s.continue_(tid).unwrap();
    let mut ended = false;
    for _ in 0..100 {
        match s.next_event(Duration::from_millis(100)) {
            Some(Event::Output { text, .. }) => eprintln!("[debuggee] {}", text.trim_end()),
            Some(Event::Exited { code }) => eprintln!("exited code={code}"),
            Some(Event::Terminated) => {
                ended = true;
                break;
            }
            _ => {}
        }
    }
    assert!(ended, "terminated event");
    s.disconnect();
    let _ = std::fs::remove_dir_all(&dir);
}
