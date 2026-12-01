//! Full session lifecycle against a scripted in-process adapter (JSON over pipes).

use dap::framing::{read_message, write_message};
use dap::pipe::pipe;
use dap::transport::Transport;
use dap::*;
use serde_json::{json, Value};
use std::io::BufReader;
use std::sync::{Arc, Mutex};
use std::time::Duration;

type Log = Arc<Mutex<Vec<Value>>>;

struct FakeAdapter {
    log: Log,
}

impl Adapter for FakeAdapter {
    fn name(&self) -> String {
        "fake".into()
    }
    fn connect(&self) -> Result<Transport> {
        let (to_adapter_w, to_adapter_r) = pipe();
        let (from_adapter_w, from_adapter_r) = pipe();
        let log = self.log.clone();
        std::thread::spawn(move || serve(BufReader::new(to_adapter_r), from_adapter_w, log));
        Ok(Transport { reader: Box::new(BufReader::new(from_adapter_r)), writer: Box::new(to_adapter_w), child: None })
    }
}

/// debugpy-like ordering: `initialized` after launch, launch response after configurationDone.
fn serve(mut rx: BufReader<dap::pipe::PipeReader>, mut tx: dap::pipe::PipeWriter, log: Log) {
    let mut seq = 100;
    let mut launch_seq = 0;
    let mut send = |v: Value| {
        seq += 1;
        let mut v = v;
        v["seq"] = json!(seq);
        write_message(&mut tx, &v).unwrap();
    };
    while let Ok(Some(req)) = read_message(&mut rx) {
        log.lock().unwrap().push(req.clone());
        let (rs, cmd) = (req["seq"].clone(), req["command"].as_str().unwrap_or("").to_string());
        let args = &req["arguments"];
        let ok = |body: Value| json!({"type":"response","request_seq":rs,"success":true,"command":cmd,"body":body});
        match cmd.as_str() {
            "initialize" => send(ok(json!({"supportsConfigurationDoneRequest": true}))),
            "launch" => {
                launch_seq = rs.as_i64().unwrap();
                send(json!({"type":"event","event":"initialized"}));
            }
            "setBreakpoints" => {
                let n = args["breakpoints"].as_array().unwrap().len();
                let bps: Vec<Value> = args["breakpoints"].as_array().unwrap().iter().map(|b| json!({"verified": true, "line": b["line"]})).collect();
                assert!(n > 0);
                send(ok(json!({"breakpoints": bps})));
            }
            "configurationDone" => {
                send(ok(json!({})));
                send(json!({"type":"response","request_seq":launch_seq,"success":true,"command":"launch"}));
                send(json!({"type":"event","event":"output","body":{"category":"stdout","output":"hello\n"}}));
                send(json!({"type":"event","event":"stopped","body":{"reason":"breakpoint","threadId":1,"allThreadsStopped":true}}));
            }
            "threads" => send(ok(json!({"threads":[{"id":1,"name":"main"}]}))),
            "stackTrace" => send(ok(json!({"stackFrames":[
                {"id":1000,"name":"main","source":{"path":"/w/a.rs"},"line":7,"column":1},
                {"id":1001,"name":"start","line":1,"column":1}]}))),
            "scopes" => send(ok(json!({"scopes":[{"name":"Locals","variablesReference":10}]}))),
            "variables" => {
                let vars = if args["variablesReference"] == 10 {
                    json!([{"name":"x","value":"41","type":"i32"},{"name":"p","value":"Point","variablesReference":11}])
                } else {
                    json!([{"name":"a","value":"1","type":"i32"}])
                };
                send(ok(json!({"variables": vars})));
            }
            "evaluate" => send(ok(json!({"result": format!("={}", args["expression"].as_str().unwrap())}))),
            "next" => {
                send(ok(json!({})));
                send(json!({"type":"event","event":"stopped","body":{"reason":"step","threadId":1}}));
            }
            "continue" => send(ok(json!({"allThreadsContinued": true}))),
            "disconnect" => {
                send(ok(json!({})));
                send(json!({"type":"event","event":"terminated"}));
                break;
            }
            _ => send(json!({"type":"response","request_seq":rs,"success":false,"command":cmd,"message":"unsupported"})),
        }
    }
}

fn wait_for(s: &mut Session, pred: impl Fn(&Event) -> bool) -> Event {
    for _ in 0..100 {
        match s.next_event(Duration::from_millis(100)) {
            Some(e) if pred(&e) => return e,
            _ => {}
        }
    }
    panic!("expected event never arrived");
}

#[test]
fn breakpoint_hit_stack_variables_step_terminate() {
    let log: Log = Arc::default();
    let bp = SourceBreakpoint {
        line: 7,
        condition: Some("x > 1".into()),
        hit_condition: Some("3".into()),
        log_message: None,
    };
    let spec = StartSpec {
        request: "launch".into(),
        config: json!({"program": "/w/a.out"}),
        breakpoints: vec![("/w/a.rs".into(), vec![bp, SourceBreakpoint { log_message: Some("x={x}".into()), ..SourceBreakpoint::at(9) }])],
    };
    let mut s = Session::start(&FakeAdapter { log: log.clone() }, &spec).expect("session starts");

    // Breakpoint payload reached the adapter with condition, hit count and logpoint intact.
    let sent = log.lock().unwrap().iter().find(|r| r["command"] == "setBreakpoints").cloned().unwrap();
    assert_eq!(sent["arguments"]["breakpoints"][0]["condition"], "x > 1");
    assert_eq!(sent["arguments"]["breakpoints"][0]["hitCondition"], "3");
    assert_eq!(sent["arguments"]["breakpoints"][1]["logMessage"], "x={x}");

    let out = wait_for(&mut s, |e| matches!(e, Event::Output { .. }));
    assert_eq!(out, Event::Output { category: "stdout".into(), text: "hello\n".into() });
    let Event::Stopped { reason, thread_id, .. } = wait_for(&mut s, |e| matches!(e, Event::Stopped { .. })) else { unreachable!() };
    assert_eq!((reason.as_str(), thread_id), ("breakpoint", Some(1)));

    assert_eq!(s.threads().unwrap()[0].name, "main");
    let frames = s.stack_trace(1).unwrap();
    assert_eq!((frames[0].name.as_str(), frames[0].line), ("main", 7));
    assert_eq!(frames[0].source.as_ref().unwrap().path.as_deref(), Some("/w/a.rs"));

    let scopes = s.scopes(frames[0].id).unwrap();
    let vars = s.variables(scopes[0].variables_reference).unwrap();
    assert_eq!(vars[0].value, "41");
    assert_eq!(vars[0].type_name.as_deref(), Some("i32"), "type survives the wire");
    // Lazy expansion: only the structured variable has a reference to fetch.
    assert_eq!(vars[0].variables_reference, 0);
    assert_eq!(s.variables(vars[1].variables_reference).unwrap()[0].name, "a");

    let r = s.evaluate("x+1", Some(frames[0].id), EvalContext::Watch).unwrap();
    assert_eq!(r.result, "=x+1");

    s.next(1).unwrap();
    let Event::Stopped { reason, .. } = wait_for(&mut s, |e| matches!(e, Event::Stopped { .. })) else { unreachable!() };
    assert_eq!(reason, "step");
    s.continue_(1).unwrap();

    assert!(matches!(s.pause(1), Err(DapError::Adapter(_))), "adapter failure surfaces as an error");

    let client_log = log.clone();
    s.disconnect();
    let cmds: Vec<String> = client_log.lock().unwrap().iter().map(|r| r["command"].as_str().unwrap().to_string()).collect();
    let pos = |c: &str| cmds.iter().position(|x| x == c).unwrap();
    assert!(pos("initialize") < pos("launch") && pos("launch") < pos("setBreakpoints"));
    assert!(pos("setBreakpoints") < pos("configurationDone"));
    assert_eq!(cmds.last().map(String::as_str), Some("disconnect"));
}

#[test]
fn adapter_exit_is_reported_as_closed() {
    struct Dead;
    impl Adapter for Dead {
        fn name(&self) -> String {
            "dead".into()
        }
        fn connect(&self) -> Result<Transport> {
            // Reader is at EOF and the writer's far end is gone: a crashed adapter.
            let (_closed_w, r) = pipe();
            Ok(Transport { reader: Box::new(BufReader::new(r)), writer: Box::new(pipe().0), child: None })
        }
    }
    let spec = StartSpec { request: "launch".into(), config: json!({}), breakpoints: vec![] };
    assert!(Session::start(&Dead, &spec).is_err());
}
