//! Browser backend: a pure-Rust Chrome DevTools Protocol (CDP) driver.
//!
//! Drives a real Chrome/Brave/Chromium (headless by default) through
//! `chromiumoxide`; no Python or sidecar process. Callers keep using
//! [`BrowserState::cmd`] with the same JSON action protocol.
mod actions;
mod binary;
mod session;

use regex::Regex;
use serde_json::{json, Value};
use session::BrowserProc;
use std::time::Duration;

pub use binary::resolve_browser;

pub struct BrowserSession {
    pub url: String,
    pub html: String,
    pub text: String,
    pub title: String,
}

pub struct SendBrowser(pub BrowserSession);
unsafe impl Send for SendBrowser {}
unsafe impl Sync for SendBrowser {}

pub struct BrowserState {
    /// Cached view of the current page (kept in sync so existing readers work).
    pub browser: tokio::sync::Mutex<Option<SendBrowser>>,
    /// The live CDP session.
    pub proc: tokio::sync::Mutex<Option<BrowserProc>>,
    /// Preferred launch mode: true = headless (default), false = visible window.
    pub headless: tokio::sync::Mutex<bool>,
    /// Headless flag used for the currently running session (if any).
    active_headless: tokio::sync::Mutex<Option<bool>>,
}

impl Default for BrowserState {
    fn default() -> Self {
        Self::new()
    }
}

impl BrowserState {
    pub fn new() -> Self {
        Self {
            browser: tokio::sync::Mutex::new(None),
            proc: tokio::sync::Mutex::new(None),
            headless: tokio::sync::Mutex::new(true),
            active_headless: tokio::sync::Mutex::new(None),
        }
    }

    /// Close the browser and drop the cached page.
    pub async fn stop_sidecar(&self) {
        if let Some(p) = self.proc.lock().await.take() {
            p.shutdown().await;
        }
        *self.browser.lock().await = None;
        *self.active_headless.lock().await = None;
    }

    /// Start the browser if it isn't running yet, in the preferred mode.
    pub async fn ensure_started(&self) -> Result<(), String> {
        let headless = *self.headless.lock().await;
        self.ensure_started_with(headless).await
    }

    /// Start (or restart on a mode change / crash) the browser.
    pub async fn ensure_started_with(&self, headless: bool) -> Result<(), String> {
        *self.headless.lock().await = headless;
        let needs_restart = {
            let guard = self.proc.lock().await;
            guard.as_ref().is_some_and(|p| !p.is_alive())
                || (guard.is_some() && *self.active_headless.lock().await != Some(headless))
        };
        if needs_restart {
            self.stop_sidecar().await;
        }
        let mut guard = self.proc.lock().await;
        if guard.is_none() {
            *guard = Some(BrowserProc::start(headless).await?);
            *self.active_headless.lock().await = Some(headless);
        }
        Ok(())
    }

    /// Run a browser action against the live session (auto-starts it).
    pub async fn cmd(&self, action: &str, args: Value, timeout_s: u64) -> Result<Value, String> {
        match action {
            "close" => {
                self.stop_sidecar().await;
                return Ok(json!({ "status": "closed" }));
            }
            "open" => {
                let headless = args["headless"].as_bool();
                let want = match headless {
                    Some(h) => h,
                    None => *self.headless.lock().await,
                };
                self.ensure_started_with(want).await?;
                return Ok(json!({ "status": "ready" }));
            }
            _ => self.ensure_started().await?,
        }
        let guard = self.proc.lock().await;
        let p = guard.as_ref().ok_or("browser session missing")?;
        tokio::time::timeout(
            Duration::from_secs(timeout_s),
            actions::run(p, action, &args),
        )
        .await
        .map_err(|_| format!("browser action '{action}' timed out after {timeout_s}s"))?
    }

    /// PNG bytes of the current page (viewport, or the full page).
    pub async fn screenshot_png(&self, full_page: bool) -> Result<Vec<u8>, String> {
        self.ensure_started().await?;
        let guard = self.proc.lock().await;
        let p = guard.as_ref().ok_or("browser session missing")?;
        actions::screenshot_png(&p.page, full_page).await
    }

    /// Refresh the cached session from the live page so DOM/text readers see
    /// the real rendered content.
    pub async fn refresh_cache(&self, url_hint: &str) {
        if let Ok(content) = self.cmd("content", json!({}), 30).await {
            let get = |k: &str| {
                content
                    .get(k)
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string()
            };
            let url = {
                let u = get("url");
                if u.is_empty() {
                    url_hint.to_string()
                } else {
                    u
                }
            };
            *self.browser.lock().await = Some(SendBrowser(BrowserSession {
                url,
                html: get("html"),
                text: get("text"),
                title: get("title"),
            }));
        }
    }
}

fn strip_html(html: &str) -> String {
    let mut stripped = String::new();
    let mut in_tag = false;
    let mut in_script_or_style = false;
    let mut tag_buffer = String::new();

    let chars = html.chars().peekable();
    for c in chars {
        if c == '<' {
            in_tag = true;
            tag_buffer.clear();
        } else if c == '>' && in_tag {
            in_tag = false;
            let tag_lower = tag_buffer.to_lowercase();
            if tag_lower.starts_with("script") {
                in_script_or_style = true;
            } else if tag_lower.starts_with("/script") {
                in_script_or_style = false;
            } else if tag_lower.starts_with("style") {
                in_script_or_style = true;
            } else if tag_lower.starts_with("/style") {
                in_script_or_style = false;
            }
            if tag_lower.starts_with("div")
                || tag_lower.starts_with("/div")
                || tag_lower.starts_with("p")
                || tag_lower.starts_with("/p")
                || tag_lower.starts_with("li")
                || tag_lower.starts_with("/li")
                || tag_lower.starts_with("br")
                || tag_lower.starts_with("h")
            {
                stripped.push(' ');
            }
        } else if in_tag {
            tag_buffer.push(c);
        } else if !in_script_or_style {
            stripped.push(c);
        }
    }

    let mut clean = String::new();
    let mut last_was_space = false;
    for c in stripped.chars() {
        if c.is_whitespace() {
            if !last_was_space {
                clean.push(' ');
                last_was_space = true;
            }
        } else {
            clean.push(c);
            last_was_space = false;
        }
    }
    clean.trim().to_string()
}

fn get_content_summary_internal(html: &str, text: &str) -> Value {
    let mut links = Vec::new();
    if let Ok(re_a) = Regex::new(r#"<a\s+[^>]*?href=["']([^"']*)["'][^>]*>(.*?)</a>"#) {
        for cap in re_a.captures_iter(html) {
            let href = cap.get(1).map(|m| m.as_str()).unwrap_or("").to_string();
            let text_val = strip_html(cap.get(2).map(|m| m.as_str()).unwrap_or(""));
            if text_val.len() > 5 && href.starts_with("http") {
                links.push(json!({
                    "text": text_val,
                    "href": href
                }));
                if links.len() >= 15 {
                    break;
                }
            }
        }
    }

    let mut headers = Vec::new();
    if let Ok(re_h) = Regex::new(r#"<h[1-3][^>]*>(.*?)</h[1-3]>"#) {
        for cap in re_h.captures_iter(html) {
            let val = strip_html(cap.get(1).map(|m| m.as_str()).unwrap_or(""));
            if !val.is_empty() {
                headers.push(val);
            }
        }
    }

    json!({
        "text": text.chars().take(5000).collect::<String>(),
        "links": links,
        "headers": headers
    })
}

/// Tauri-free variant: callable by the engine via its `Arc<BrowserState>`
/// (no `tauri::State`), so the native shell can use it too.
pub async fn browser_content_summary_for(
    bs: &std::sync::Arc<BrowserState>,
) -> Result<Value, String> {
    let content = bs.cmd("content", json!({}), 30).await?;
    let html = content.get("html").and_then(|v| v.as_str()).unwrap_or("");
    let text = content.get("text").and_then(|v| v.as_str()).unwrap_or("");
    Ok(get_content_summary_internal(html, text))
}

#[cfg(test)]
mod live_tests {
    use super::*;

    /// Needs a local Chrome/Brave/Chromium: `cargo test -p engine --lib browser::live_tests -- --ignored`.
    #[tokio::test]
    #[ignore]
    async fn drives_a_real_browser_over_cdp() {
        let bs = BrowserState::new();
        let page = "data:text/html,<title>T</title><input id=a><button onclick=\"document.title=document.getElementById('a').value\">go</button>";
        let nav = bs
            .cmd("navigate", json!({ "url": page }), 30)
            .await
            .unwrap();
        assert_eq!(nav["title"], "T");
        bs.cmd("fill", json!({ "selector": "#a", "value": "hello" }), 10)
            .await
            .unwrap();
        bs.cmd("click", json!({ "selector": "button" }), 10)
            .await
            .unwrap();
        let title = bs
            .cmd("eval", json!({ "script": "document.title" }), 10)
            .await
            .unwrap();
        assert_eq!(title["value"], "hello");
        let stealth = bs
            .cmd("eval", json!({ "script": "[navigator.webdriver, navigator.languages.length > 0, navigator.plugins.length > 0, typeof window.chrome, navigator.userAgent.includes('Headless')]" }), 10)
            .await
            .unwrap();
        assert_eq!(
            stealth["value"],
            json!([false, true, true, "object", false])
        );
        let c = bs.cmd("content", json!({}), 10).await.unwrap();
        assert!(c["html"].as_str().unwrap().contains("<input"));
        assert!(bs
            .screenshot_png(false)
            .await
            .unwrap()
            .starts_with(&[0x89, b'P', b'N', b'G']));
        bs.stop_sidecar().await;
    }
}
