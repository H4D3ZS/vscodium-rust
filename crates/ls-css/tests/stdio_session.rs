//! Real stdio LSP session against the built binary.

use ls_css::rpc::{read_message, write_message};
use serde_json::{json, Value};
use std::io::BufReader;
use std::process::{Command, Stdio};

struct Session {
    child: std::process::Child,
    r: BufReader<std::process::ChildStdout>,
    next_id: u64,
}

impl Session {
    fn start() -> Session {
        let mut child = Command::new(env!("CARGO_BIN_EXE_vscodium-css-ls"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("spawn");
        let r = BufReader::new(child.stdout.take().unwrap());
        Session { child, r, next_id: 1 }
    }

    fn send(&mut self, v: Value) {
        write_message(self.child.stdin.as_mut().unwrap(), &v).unwrap();
    }

    fn notify(&mut self, method: &str, params: Value) {
        self.send(json!({"jsonrpc": "2.0", "method": method, "params": params}));
    }

    /// Send a request; return (result, notifications received before it).
    fn request(&mut self, method: &str, params: Value) -> (Value, Vec<Value>) {
        let id = self.next_id;
        self.next_id += 1;
        self.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        let mut notes = Vec::new();
        loop {
            let m = read_message(&mut self.r).unwrap().expect("server closed");
            if m["id"] == json!(id) {
                assert!(m.get("error").is_none(), "{m}");
                return (m["result"].clone(), notes);
            }
            notes.push(m);
        }
    }
}

#[test]
fn initialize_open_diagnose_complete_hover_shutdown() {
    let mut s = Session::start();
    let (init, _) = s.request("initialize", json!({"processId": null, "rootUri": null, "capabilities": {}}));
    assert_eq!(init["capabilities"]["hoverProvider"], true);
    s.notify("initialized", json!({}));
    let uri = "file:///tmp/session.css";
    let text = "a {\n  colr: red;\n  dis\n}\n";
    s.notify(
        "textDocument/didOpen",
        json!({"textDocument": {"uri": uri, "languageId": "css", "version": 1, "text": text}}),
    );
    // Any request flushes the diagnostics notification ahead of its response.
    let (hover, notes) = s.request(
        "textDocument/hover",
        json!({"textDocument": {"uri": uri}, "position": {"line": 1, "character": 3}}),
    );
    let diag = notes.iter().find(|n| n["method"] == "textDocument/publishDiagnostics").expect("diagnostics");
    let msgs: Vec<&str> = diag["params"]["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["message"].as_str().unwrap())
        .collect();
    assert!(msgs.iter().any(|m| m.contains("colr")), "{msgs:?}");
    assert!(hover.is_null(), "unknown property has no hover");
    let (comp, _) = s.request(
        "textDocument/completion",
        json!({"textDocument": {"uri": uri}, "position": {"line": 2, "character": 5}}),
    );
    assert!(comp["items"].as_array().unwrap().iter().any(|i| i["label"] == "display"));
    s.notify(
        "textDocument/didChange",
        json!({"textDocument": {"uri": uri, "version": 2}, "contentChanges": [{"text": "a { display: flex; }"}]}),
    );
    let (hover, notes) = s.request(
        "textDocument/hover",
        json!({"textDocument": {"uri": uri}, "position": {"line": 0, "character": 7}}),
    );
    assert!(hover["contents"]["value"].as_str().unwrap().contains("display"));
    let diag = notes.iter().find(|n| n["method"] == "textDocument/publishDiagnostics").unwrap();
    assert!(diag["params"]["diagnostics"].as_array().unwrap().is_empty());
    let (res, _) = s.request("shutdown", Value::Null);
    assert!(res.is_null());
    s.notify("exit", Value::Null);
    assert!(s.child.wait().unwrap().success());
}
