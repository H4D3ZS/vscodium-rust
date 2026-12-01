//! Minimal client for `lemond`'s management API (`/v1/*`), as documented in
//! lemonade-sdk/lemonade `docs/api/lemonade.md`: health, system-info, install
//! (backend), pull (model, SSE progress), load, shutdown.

use super::super::download::{Phase, Progress};
use futures_util::StreamExt;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Backend installs and model loads can include large downloads.
const LONG: Duration = Duration::from_secs(30 * 60);

pub struct LemonadeClient {
    root: String,
    http: reqwest::Client,
}

/// Incremental parser for a `text/event-stream` body.
#[derive(Default)]
pub struct SseParser {
    buf: String,
}

impl SseParser {
    /// Feed bytes; returns the `(event, data)` pairs completed by them.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<(String, String)> {
        self.buf.push_str(&String::from_utf8_lossy(bytes).replace("\r\n", "\n"));
        let mut out = Vec::new();
        while let Some(end) = self.buf.find("\n\n") {
            let block: String = self.buf.drain(..end + 2).collect();
            let (mut event, mut data) = (String::from("message"), Vec::new());
            for line in block.lines() {
                if let Some(v) = line.strip_prefix("event:") {
                    event = v.trim().to_string();
                } else if let Some(v) = line.strip_prefix("data:") {
                    data.push(v.trim_start().to_string());
                }
            }
            if !data.is_empty() {
                out.push((event, data.join("\n")));
            }
        }
        out
    }
}

/// Map a `progress` event's JSON to our [`Progress`].
pub fn progress_from_event(v: &Value) -> Progress {
    let n = |k: &str| v.get(k).and_then(Value::as_u64).unwrap_or(0);
    let total = n("total_download_size").max(n("bytes_total"));
    let done = n("cumulative_bytes_downloaded").max(n("bytes_downloaded"));
    Progress { phase: Phase::Downloading, downloaded: done, total }
}

/// State of `recipes.<recipe>.backends.<backend>` in a `/v1/system-info` body:
/// `unsupported`, `installable`, `installed`, ...
pub fn backend_state(system_info: &Value, recipe: &str, backend: &str) -> Option<String> {
    system_info
        .pointer(&format!("/recipes/{recipe}/backends/{backend}/state"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

impl LemonadeClient {
    pub fn new(root_url: &str) -> Self {
        Self { root: root_url.trim_end_matches('/').to_string(), http: reqwest::Client::new() }
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.root)
    }

    async fn check(resp: reqwest::Response) -> Result<reqwest::Response, String> {
        if resp.status().is_success() {
            return Ok(resp);
        }
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        Err(format!("Lemonade returned {status}: {}", body.chars().take(300).collect::<String>()))
    }

    async fn get_json(&self, path: &str) -> Result<Value, String> {
        let r = self.http.get(self.url(path)).timeout(Duration::from_secs(10)).send().await;
        let r = Self::check(r.map_err(|e| e.to_string())?).await?;
        r.json().await.map_err(|e| e.to_string())
    }

    async fn post(&self, path: &str, body: Value, timeout: Duration) -> Result<Value, String> {
        let r = self.http.post(self.url(path)).json(&body).timeout(timeout).send().await;
        let r = Self::check(r.map_err(|e| e.to_string())?).await?;
        Ok(r.json().await.unwrap_or(Value::Null))
    }

    pub async fn health(&self) -> Result<Value, String> {
        self.get_json("/v1/health").await
    }

    pub async fn system_info(&self) -> Result<Value, String> {
        self.get_json("/v1/system-info").await
    }

    pub async fn install_backend(&self, recipe: &str, backend: &str) -> Result<(), String> {
        let body = json!({"recipe": recipe, "backend": backend, "stream": false});
        self.post("/v1/install", body, LONG).await.map(|_| ())
    }

    pub async fn load(&self, model: &str, ctx_size: Option<u64>, llamacpp_backend: Option<&str>) -> Result<(), String> {
        let mut body = json!({"model_name": model});
        if let Some(c) = ctx_size {
            body["ctx_size"] = json!(c);
        }
        if let Some(b) = llamacpp_backend {
            body["llamacpp_backend"] = json!(b);
        }
        self.post("/v1/load", body, LONG).await.map(|_| ())
    }

    pub async fn shutdown(&self) -> Result<(), String> {
        self.post("/internal/shutdown", json!({}), Duration::from_secs(10)).await.map(|_| ())
    }

    /// Download `model`, reporting progress. Dropping the stream (on cancel)
    /// cancels the server-side job.
    pub async fn pull(
        &self,
        model: &str,
        on_progress: &(dyn Fn(Progress) + Send + Sync),
        cancel: &AtomicBool,
    ) -> Result<(), String> {
        let body = json!({"model_name": model, "stream": true});
        let r = self.http.post(self.url("/v1/pull")).json(&body).timeout(LONG).send().await;
        let resp = Self::check(r.map_err(|e| e.to_string())?).await?;
        let mut stream = resp.bytes_stream();
        let mut sse = SseParser::default();
        while let Some(chunk) = stream.next().await {
            if cancel.load(Ordering::Relaxed) {
                return Err("download cancelled".into());
            }
            for (event, data) in sse.push(&chunk.map_err(|e| e.to_string())?) {
                let v: Value = serde_json::from_str(&data).unwrap_or(Value::Null);
                match event.as_str() {
                    "progress" => on_progress(progress_from_event(&v)),
                    "error" => return Err(v.get("error").and_then(Value::as_str).unwrap_or("pull failed").to_string()),
                    "complete" => return Ok(()),
                    _ => {}
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sse_parser_handles_split_chunks_and_crlf() {
        let mut p = SseParser::default();
        assert!(p.push(b"event: progress\ndata: {\"percent\"").is_empty());
        let out = p.push(b": 5}\n\nevent: complete\r\ndata: {}\r\n\r\n");
        assert_eq!(out, [("progress".to_string(), "{\"percent\": 5}".to_string()), ("complete".to_string(), "{}".to_string())]);
    }

    #[test]
    fn progress_uses_overall_numbers_when_present() {
        let v = json!({"bytes_downloaded": 10, "bytes_total": 100, "total_download_size": 500, "cumulative_bytes_downloaded": 210});
        let p = progress_from_event(&v);
        assert_eq!((p.downloaded, p.total), (210, 500));
        let single = progress_from_event(&json!({"bytes_downloaded": 7, "bytes_total": 9}));
        assert_eq!((single.downloaded, single.total), (7, 9));
    }

    #[test]
    fn backend_state_lookup() {
        let si = json!({"recipes": {"llamacpp": {"backends": {"rocm": {"state": "installable"}, "vulkan": {"state": "installed"}}}}});
        assert_eq!(backend_state(&si, "llamacpp", "rocm").as_deref(), Some("installable"));
        assert_eq!(backend_state(&si, "llamacpp", "cuda"), None);
    }
}
