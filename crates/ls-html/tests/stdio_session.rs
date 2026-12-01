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
        let mut child = Command::new(env!("CARGO_BIN_EXE_vscodium-html-ls"))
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
    assert_eq!(init["capabilities"]["linkedEditingRangeProvider"], true);
    s.notify("initialized", json!({}));
    let uri = "file:///tmp/session.html";
    let text = "<div>\n  <p class=\"a\" class=\"b\">x</p>\n  <\n  <style>a { colr: red }</style>\n</div>\n";
    s.notify(
        "textDocument/didOpen",
        json!({"textDocument": {"uri": uri, "languageId": "html", "version": 1, "text": text}}),
    );
    let (hover, notes) = s.request(
        "textDocument/hover",
        json!({"textDocument": {"uri": uri}, "position": {"line": 1, "character": 4}}),
    );
    let diag = notes.iter().find(|n| n["method"] == "textDocument/publishDiagnostics").expect("diagnostics");
    let msgs: Vec<&str> =
        diag["params"]["diagnostics"].as_array().unwrap().iter().map(|d| d["message"].as_str().unwrap()).collect();
    assert!(msgs.iter().any(|m| m.contains("Duplicate attribute")), "{msgs:?}");
    assert!(msgs.iter().any(|m| m.contains("colr")), "style diagnostics: {msgs:?}");
    assert!(hover["contents"]["value"].as_str().unwrap().contains("Paragraph"));
    let (comp, _) = s.request(
        "textDocument/completion",
        json!({"textDocument": {"uri": uri}, "position": {"line": 2, "character": 3}}),
    );
    assert!(comp["items"].as_array().unwrap().iter().any(|i| i["label"] == "section"));
    let (regions, _) = s.request("html/embeddedRegions", json!({"textDocument": {"uri": uri}}));
    assert_eq!(regions[0]["languageId"], "css");
    let (res, _) = s.request("shutdown", Value::Null);
    assert!(res.is_null());
    s.notify("exit", Value::Null);
    assert!(s.child.wait().unwrap().success());
}
