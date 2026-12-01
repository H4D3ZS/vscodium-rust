//! Per-tool and argv rules.

use super::guard::ScopeGuard;
use super::tests_guard::{approved, call, exec, toml_for, write_engagement, ID};
use serde_json::json;

#[test]
fn unverifiable_tools_are_blocked() {
    let (ws, guard) = approved();
    for tool in [
        "oc_bash",
        "oc_python",
        "oc_browser_navigate",
        "oc_browser_evaluate",
        "oc_poc_run",
        "oc_serial_write",
        "oc_workspace_write",
        "oc_http_repeater",
        "oc_http_session_create",
        "oc_graphql_request",
        "oc_api_fuzz",
        "oc_openapi_inspect",
        "oc_tool_from_the_future",
    ] {
        assert!(
            call(&guard, ws.path(), tool, json!({})).is_err(),
            "{tool} must be blocked"
        );
    }
    for tool in ["oc_bash", "oc_python", "oc_curl", "oc_msfconsole"] {
        let args = exec(tool, &["10.0.0.5"]);
        assert!(
            call(&guard, ws.path(), "oc_execute", args).is_err(),
            "{tool} must be blocked"
        );
    }
}

#[test]
fn engagement_id_is_injected_over_whatever_the_model_sent() {
    let (ws, guard) = approved();
    let args = json!({ "engagement_id": "someone-elses" });
    let sent = call(&guard, ws.path(), "oc_result_list", args).unwrap();
    assert_eq!(sent["engagement_id"], ID);
    let sent = call(
        &guard,
        ws.path(),
        "oc_execute",
        exec("oc_nmap", &["10.0.0.5"]),
    )
    .unwrap();
    assert_eq!(sent["engagement_id"], ID);
}

#[test]
fn server_engagement_gets_the_local_scope_not_the_models() {
    let ws = tempfile::tempdir().unwrap();
    let digest = write_engagement(ws.path(), &toml_for("", true));
    let guard = ScopeGuard::default();
    guard.approve(ws.path(), &digest).unwrap();
    let args = json!({ "name": "x", "targets": ["victim.net"], "objective": "recon" });
    let sent = call(&guard, ws.path(), "oc_engagement_create", args).unwrap();
    assert_eq!(sent["targets"], json!(["*.example.com", "10.0.0.0/24"]));
    assert_eq!(sent["name"], "Acme VDP");
    // Until the id is recorded, nothing else can touch a target.
    let nmap = exec("oc_nmap", &["10.0.0.5"]);
    assert!(call(&guard, ws.path(), "oc_execute", nmap)
        .unwrap_err()
        .contains("engagement_id"));
}

#[test]
fn http_request_is_scoped_and_cannot_redirect_or_spoof_host() {
    let (ws, guard) = approved();
    let get = |url: &str| json!({ "method": "GET", "url": url, "follow_redirects": true });
    let sent = call(
        &guard,
        ws.path(),
        "oc_http_request",
        get("https://api.example.com/"),
    )
    .unwrap();
    assert_eq!(sent["follow_redirects"], false);
    for url in [
        "https://evil.net/",
        "https://admin.example.com/",
        "api.example.com",
    ] {
        assert!(
            call(&guard, ws.path(), "oc_http_request", get(url)).is_err(),
            "{url}"
        );
    }
    let mut spoof = get("https://api.example.com/");
    spoof["headers"] = json!({ "HOST": "evil.net" });
    assert!(call(&guard, ws.path(), "oc_http_request", spoof).is_err());
    let mut proxy = get("https://api.example.com/");
    proxy["proxy"] = json!("http://evil.net");
    assert!(call(&guard, ws.path(), "oc_http_request", proxy).is_err());
}

#[test]
fn in_scope_commands_pass_and_get_forced_safety_flags() {
    let (ws, guard) = approved();
    let ok: &[(&str, &[&str])] = &[
        ("oc_nmap", &["-oX", "-", "10.0.0.5"]),
        (
            "oc_httpx",
            &["-u", "a.example.com", "-o", "artifacts/live.jsonl"],
        ),
        (
            "oc_nmap",
            &[
                "-sT",
                "-p80,443",
                "--top-ports=100",
                "10.0.0.5",
                "www.example.com",
            ],
        ),
        (
            "oc_httpx",
            &[
                "-u",
                "a.example.com,b.example.com",
                "-sc",
                "-H",
                "Authorization: Bearer x",
            ],
        ),
        ("oc_subfinder", &["-d", "example.com", "-silent"]),
        (
            "oc_ffuf",
            &[
                "-u",
                "https://a.example.com/FUZZ",
                "-w",
                "/usr/share/words.txt",
            ],
        ),
        (
            "oc_nuclei",
            &["-u", "https://a.example.com", "-severity", "high,critical"],
        ),
    ];
    for (tool, argv) in ok {
        let result = call(&guard, ws.path(), "oc_execute", exec(tool, argv));
        assert!(result.is_ok(), "{tool} {argv:?}: {result:?}");
    }
    let nuclei = exec("oc_nuclei", &["-u", "https://a.example.com"]);
    let sent = call(&guard, ws.path(), "oc_execute", nuclei).unwrap();
    let argv = sent["arguments"].to_string();
    assert!(
        argv.contains("-disable-redirects") && argv.contains("-no-interactsh"),
        "{argv}"
    );
}

#[test]
fn out_of_scope_and_evasive_commands_are_refused() {
    let (ws, guard) = approved();
    let bad: &[(&str, &[&str])] = &[
        ("oc_nmap", &["8.8.8.8"]),
        ("oc_nmap", &["10.0.0.5", "8.8.8.8"]),
        ("oc_nmap", &["10.0.0.0/16"]),
        ("oc_nmap", &["-iL", "targets.txt", "10.0.0.5"]),
        ("oc_nmap", &["-iR", "100", "10.0.0.5"]),
        ("oc_nmap", &["--script", "dns-brute", "10.0.0.5"]),
        ("oc_nmap", &["-sV"]),
        ("oc_nmap", &["-p", "8.8.8.8", "10.0.0.5"]),
        ("oc_nmap", &["-oN", "/etc/passwd", "10.0.0.5"]),
        ("oc_nmap", &["-oN", "/etc/passwd.txt", "10.0.0.5"]),
        ("oc_httpx", &["-u", "a.example.com", "-o", "evil.net"]),
        ("oc_httpx", &["-u", "a.example.com", "-o", "t/probe.yaml"]),
        ("oc_httpx", &["-u", "a.example.com,evil.net"]),
        ("oc_httpx", &["-l", "hosts.txt", "-u", "a.example.com"]),
        ("oc_httpx", &["-u", "a.example.com", "evil.net"]),
        ("oc_httpx", &["-u", "a.example.com", "-H", "Host: evil.net"]),
        (
            "oc_httpx",
            &["-u", "a.example.com", "-proxy", "http://evil.net"],
        ),
        ("oc_httpx", &["-u=evil.net"]),
        (
            "oc_ffuf",
            &["-u", "https://FUZZ.example.com/", "-w", "w.txt"],
        ),
        (
            "oc_ffuf",
            &["-u", "https://HOST.example.com/", "-w", "w.txt:HOST"],
        ),
        (
            "oc_ffuf",
            &["-u", "https://a.example.com/FUZZ", "-w", "w.txt", "-r"],
        ),
        (
            "oc_nuclei",
            &[
                "-u",
                "https://a.example.com",
                "-t",
                "https://evil.net/t.yaml",
            ],
        ),
        ("oc_subfinder", &["-d", "evil.net"]),
    ];
    for (tool, argv) in bad {
        let result = call(&guard, ws.path(), "oc_execute", exec(tool, argv));
        assert!(result.is_err(), "{tool} {argv:?} must be refused");
    }
    // The same rules apply when the server exposes executables by name.
    let direct = json!({ "arguments": ["8.8.8.8"] });
    assert!(call(&guard, ws.path(), "oc_nmap", direct).is_err());
}

#[test]
fn stdin_and_working_directory_cannot_smuggle_targets() {
    let (ws, guard) = approved();
    let mut args = exec("oc_httpx", &["-u", "a.example.com"]);
    args["stdin"] = json!("evil.net\n");
    assert!(call(&guard, ws.path(), "oc_execute", args)
        .unwrap_err()
        .contains("stdin"));
    let mut args = exec("oc_httpx", &["-u", "a.example.com"]);
    args["working_directory"] = json!("artifacts");
    assert!(call(&guard, ws.path(), "oc_execute", args).is_err());
}
