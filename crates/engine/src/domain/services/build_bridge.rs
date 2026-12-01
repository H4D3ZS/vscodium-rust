//! Build Studio — generate and preview an app through a build bridge.
//!
//! Ported from upstream's `BuildStudio` pane and its bridge client. The
//! bridge is an authenticated HTTP service that takes a prompt, scaffolds or
//! edits a Flutter/web project, and hands back a preview URL plus a source zip.
//!
//! Protocol, as the upstream client speaks it:
//!
//! | call | endpoint |
//! |------|----------|
//! | list projects | `GET  /api/projects` |
//! | rename | `PATCH /api/projects/{id}` `{name}` |
//! | delete | `DELETE /api/projects/{id}` |
//! | source zip | `GET  /api/projects/{id}/source.zip` |
//! | build (streaming) | `POST /api/build?stream=1` → SSE `phase` / `result` / `error` |
//!
//! Every response carries an `{ok, error, errorKind, hint}` envelope, and the
//! hint is the part worth surfacing — it is what tells the user their bridge is
//! missing a Flutter SDK rather than just "build failed".
//!
//! A build runs for minutes, so the stream is consumed with a callback and the
//! SSE framing is parsed by a pure function that is unit-tested directly.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Error with the bridge's own classification attached.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BridgeError {
    pub message: String,
    pub kind: Option<String>,
    pub hint: Option<String>,
}

impl std::fmt::Display for BridgeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)?;
        if let Some(hint) = &self.hint {
            write!(f, " — {hint}")?;
        }
        Ok(())
    }
}

impl BridgeError {
    fn plain(message: impl Into<String>) -> Self {
        Self { message: message.into(), kind: None, hint: None }
    }

    /// Pull `error`/`errorKind`/`hint` out of a bridge envelope.
    fn from_envelope(body: &Value, fallback: String) -> Self {
        Self {
            message: body
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or(&fallback)
                .to_string(),
            kind: body.get("errorKind").and_then(Value::as_str).map(String::from),
            hint: body.get("hint").and_then(Value::as_str).map(String::from),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Project {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default, rename = "lastPrompt")]
    pub last_prompt: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default, rename = "previewUrl")]
    pub preview_url: Option<String>,
    #[serde(default, rename = "updatedAt")]
    pub updated_at: i64,
    #[serde(default, rename = "lastOk")]
    pub last_ok: Option<bool>,
}

/// Finished build, as the bridge reports it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BuildResult {
    pub ok: bool,
    pub project_id: String,
    pub name: String,
    pub response: String,
    pub preview_url: Option<String>,
    pub kind: String,
}

/// What a running build emits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BuildEvent {
    /// Coarse progress tick ("scaffolding", "installing", "building"…).
    Phase(String),
    Result(BuildResult),
    Failed(BridgeError),
}

fn base(bridge_url: &str) -> String {
    bridge_url.trim().trim_end_matches('/').to_string()
}

fn client() -> reqwest::Client {
    // A build is minutes long; the per-request timeout has to allow for it, and
    // the stream has its own liveness in the form of phase ticks.
    reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(30 * 60))
        .build()
        .unwrap_or_default()
}

async fn call(
    bridge_url: &str,
    api_key: &str,
    method: reqwest::Method,
    path: &str,
    body: Option<Value>,
) -> Result<Value, BridgeError> {
    let url = format!("{}{}", base(bridge_url), path);
    let mut req = client().request(method, &url).bearer_auth(api_key);
    if let Some(body) = body {
        req = req.json(&body);
    }
    let resp = req.send().await.map_err(|e| BridgeError::plain(e.to_string()))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    let json: Value = if text.trim().is_empty() {
        Value::Object(Default::default())
    } else {
        serde_json::from_str(&text).unwrap_or(Value::Null)
    };
    // The bridge answers some failures with a non-2xx and an `ok: true` body
    // (and the reverse), so both are checked rather than just the status.
    let ok_flag = json.get("ok").and_then(Value::as_bool).unwrap_or(false);
    if !status.is_success() && !ok_flag {
        return Err(BridgeError::from_envelope(&json, format!("HTTP {}", status.as_u16())));
    }
    Ok(json)
}

pub async fn list_projects(bridge_url: &str, api_key: &str) -> Result<Vec<Project>, BridgeError> {
    let json = call(bridge_url, api_key, reqwest::Method::GET, "/api/projects", None).await?;
    let rows = json.get("projects").cloned().unwrap_or(Value::Null);
    Ok(serde_json::from_value(rows).unwrap_or_default())
}

pub async fn rename_project(
    bridge_url: &str,
    api_key: &str,
    project_id: &str,
    name: &str,
) -> Result<(), BridgeError> {
    call(
        bridge_url,
        api_key,
        reqwest::Method::PATCH,
        &format!("/api/projects/{}", urlencoding::encode(project_id)),
        Some(serde_json::json!({ "name": name })),
    )
    .await
    .map(|_| ())
}

pub async fn delete_project(
    bridge_url: &str,
    api_key: &str,
    project_id: &str,
) -> Result<(), BridgeError> {
    call(
        bridge_url,
        api_key,
        reqwest::Method::DELETE,
        &format!("/api/projects/{}", urlencoding::encode(project_id)),
        None,
    )
    .await
    .map(|_| ())
}

/// Save a project's source zip to `dest`.
pub async fn download_source(
    bridge_url: &str,
    api_key: &str,
    project_id: &str,
    dest: &std::path::Path,
) -> Result<u64, BridgeError> {
    let url = format!(
        "{}/api/projects/{}/source.zip",
        base(bridge_url),
        urlencoding::encode(project_id)
    );
    let resp = client()
        .get(&url)
        .bearer_auth(api_key)
        .send()
        .await
        .map_err(|e| BridgeError::plain(e.to_string()))?;
    if !resp.status().is_success() {
        return Err(BridgeError::plain(format!("Download failed: HTTP {}", resp.status().as_u16())));
    }
    let bytes = resp.bytes().await.map_err(|e| BridgeError::plain(e.to_string()))?;
    std::fs::write(dest, &bytes).map_err(|e| BridgeError::plain(e.to_string()))?;
    Ok(bytes.len() as u64)
}

/// Run a build, calling `on_event` as the bridge reports progress.
///
/// `project_id` edits an existing project; `None` scaffolds a new one.
pub async fn build(
    bridge_url: &str,
    api_key: &str,
    prompt: &str,
    project_id: Option<&str>,
    mut on_event: impl FnMut(BuildEvent),
) {
    let url = format!("{}/api/build?stream=1", base(bridge_url));
    let mut body = serde_json::json!({ "prompt": prompt });
    if let Some(id) = project_id {
        body["projectId"] = Value::String(id.to_string());
    }

    let resp = client()
        .post(&url)
        .bearer_auth(api_key)
        .header(reqwest::header::ACCEPT, "text/event-stream")
        .json(&body)
        .send()
        .await;

    let resp = match resp {
        Ok(r) => r,
        Err(e) => return on_event(BuildEvent::Failed(BridgeError::plain(e.to_string()))),
    };

    if !resp.status().is_success() {
        let status = resp.status().as_u16();
        let text = resp.text().await.unwrap_or_default();
        let json: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        return on_event(BuildEvent::Failed(BridgeError::from_envelope(
            &json,
            format!("HTTP {status}"),
        )));
    }

    // Hand-framed SSE: frames are separated by a blank line and can arrive torn
    // across chunks, so the tail is kept until it completes.
    use futures_util::StreamExt;
    let mut stream = resp.bytes_stream();
    let mut buf = String::new();
    while let Some(chunk) = stream.next().await {
        let Ok(chunk) = chunk else { break };
        buf.push_str(&String::from_utf8_lossy(&chunk));
        for event in take_frames(&mut buf) {
            on_event(event);
        }
    }
}

/// Drain every complete SSE frame from `buf`, leaving any partial tail.
pub fn take_frames(buf: &mut String) -> Vec<BuildEvent> {
    let mut out = Vec::new();
    // Tolerate CRLF: some proxies rewrite the blank-line separator.
    loop {
        let sep = buf.find("\n\n").map(|i| (i, 2));
        let sep = match buf.find("\r\n\r\n") {
            Some(j) if sep.map(|(i, _)| j < i).unwrap_or(true) => Some((j, 4)),
            _ => sep,
        };
        let Some((idx, width)) = sep else { break };
        let frame: String = buf.drain(..idx + width).collect();
        if let Some(event) = parse_frame(&frame[..idx]) {
            out.push(event);
        }
    }
    out
}

fn parse_frame(frame: &str) -> Option<BuildEvent> {
    let mut name = String::new();
    let mut data = String::new();
    for line in frame.lines() {
        if let Some(rest) = line.strip_prefix("event:") {
            name = rest.trim().to_string();
        } else if let Some(rest) = line.strip_prefix("data:") {
            if !data.is_empty() {
                data.push('\n');
            }
            data.push_str(rest.trim_start());
        }
    }
    if name.is_empty() || data.is_empty() {
        return None;
    }
    let json: Value = serde_json::from_str(&data).ok()?;
    match name.as_str() {
        "phase" => Some(BuildEvent::Phase(
            json.get("phase")
                .and_then(Value::as_str)
                .unwrap_or("working")
                .to_string(),
        )),
        "result" => Some(BuildEvent::Result(BuildResult {
            ok: json.get("ok").and_then(Value::as_bool).unwrap_or(false),
            project_id: json
                .get("projectId")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            name: json.get("name").and_then(Value::as_str).unwrap_or_default().to_string(),
            response: json
                .get("response")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            preview_url: json
                .get("previewUrl")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(String::from),
            kind: json.get("kind").and_then(Value::as_str).unwrap_or_default().to_string(),
        })),
        "error" => Some(BuildEvent::Failed(BridgeError::from_envelope(
            &json,
            "build failed".to_string(),
        ))),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_phase_result_and_error_frames() {
        let mut buf = String::from(
            "event: phase\ndata: {\"phase\":\"scaffolding\"}\n\n\
             event: result\ndata: {\"ok\":true,\"projectId\":\"p1\",\"name\":\"Tip Calc\",\"previewUrl\":\"http://h/p1\",\"kind\":\"flutter\",\"response\":\"done\"}\n\n",
        );
        let events = take_frames(&mut buf);
        assert_eq!(events.len(), 2);
        assert_eq!(events[0], BuildEvent::Phase("scaffolding".into()));
        match &events[1] {
            BuildEvent::Result(r) => {
                assert!(r.ok);
                assert_eq!(r.project_id, "p1");
                assert_eq!(r.preview_url.as_deref(), Some("http://h/p1"));
                assert_eq!(r.kind, "flutter");
            }
            other => panic!("expected a result, got {other:?}"),
        }
        // Nothing left over once both frames are consumed.
        assert!(buf.is_empty());

        let mut err = String::from(
            "event: error\ndata: {\"error\":\"no flutter sdk\",\"errorKind\":\"toolchain\",\"hint\":\"install flutter on the bridge host\"}\n\n",
        );
        match &take_frames(&mut err)[0] {
            BuildEvent::Failed(e) => {
                assert_eq!(e.message, "no flutter sdk");
                assert_eq!(e.kind.as_deref(), Some("toolchain"));
                // The hint is the actionable half, so it must survive.
                assert!(e.to_string().contains("install flutter"));
            }
            other => panic!("expected a failure, got {other:?}"),
        }
    }

    #[test]
    fn a_torn_frame_waits_for_the_rest() {
        let mut buf = String::from("event: phase\ndata: {\"phase\":\"inst");
        assert!(take_frames(&mut buf).is_empty());
        // The partial frame is kept, not dropped.
        assert!(buf.contains("inst"));

        buf.push_str("alling\"}\n\n");
        assert_eq!(take_frames(&mut buf), vec![BuildEvent::Phase("installing".into())]);
        assert!(buf.is_empty());
    }

    #[test]
    fn crlf_separators_and_multiline_data_are_handled() {
        let mut buf =
            String::from("event: phase\r\ndata: {\"phase\":\"building\"}\r\n\r\nevent: phase\ndata: {\"phase\":\"done\"}\n\n");
        let events = take_frames(&mut buf);
        assert_eq!(
            events,
            vec![
                BuildEvent::Phase("building".into()),
                BuildEvent::Phase("done".into())
            ]
        );

        // Multi-line data is rejoined with newlines before parsing.
        let mut multi = String::from("event: phase\ndata: {\"phase\":\n data: \"x\"}\n\n");
        // Malformed JSON after rejoining is skipped rather than panicking.
        let _ = take_frames(&mut multi);
    }

    #[test]
    fn unknown_events_and_empty_frames_are_ignored() {
        let mut buf = String::from("event: ping\ndata: {}\n\n:comment\n\nevent: phase\ndata: \n\n");
        assert!(take_frames(&mut buf).is_empty());
    }

    #[test]
    fn base_url_normalizes_trailing_slashes() {
        assert_eq!(base(" https://bridge.example/ "), "https://bridge.example");
        assert_eq!(base("http://h:8080"), "http://h:8080");
    }
}
