//! A live Chromium session driven over the Chrome DevTools Protocol.
//!
//! The CDP connection (handler loop, listeners) lives on a private tokio
//! runtime so a session survives callers that build short-lived runtimes
//! (the GUI browser panel does). `Page`/`Browser` handles are channel-based,
//! so they can be awaited from any runtime.
use super::binary::resolve_browser;
use chromiumoxide::cdp::browser_protocol::network::{
    EnableParams as NetworkEnable, EventResponseReceived, ResourceType,
};
use chromiumoxide::{Browser, BrowserConfig, Page};
use futures::StreamExt;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tokio::runtime::{Builder, Runtime};
use tokio::task::JoinHandle;

/// Minimal anti-detection patch, injected before any page script runs
/// (`Page.addScriptToEvaluateOnNewDocument`).
pub const STEALTH_JS: &str = r#"(() => {
  const def = (o, k, get) => { try { Object.defineProperty(o, k, { get, configurable: true }); } catch (_) {} };
  def(Navigator.prototype, 'webdriver', () => false);
  def(Navigator.prototype, 'languages', () => ['en-US', 'en']);
  def(Navigator.prototype, 'plugins', () => {
    const names = ['PDF Viewer', 'Chrome PDF Viewer', 'Chromium PDF Viewer', 'Microsoft Edge PDF Viewer', 'WebKit built-in PDF'];
    const list = names.map(name => ({ name, filename: 'internal-pdf-viewer', description: 'Portable Document Format', length: 1 }));
    Object.setPrototypeOf(list, PluginArray.prototype);
    return list;
  });
  if (!window.chrome) {
    window.chrome = { runtime: {}, app: { isInstalled: false }, csi() {}, loadTimes() {} };
  }
})();"#;

/// Status + (lower-cased) headers of the latest main-frame document response.
#[derive(Default)]
pub struct NavInfo {
    pub status: Option<i64>,
    pub headers: Value,
}

pub struct BrowserProc {
    pub page: Page,
    pub nav: Arc<Mutex<NavInfo>>,
    browser: Browser,
    tasks: Vec<JoinHandle<()>>,
    /// Fresh profile per session; declared last so it is removed after the browser exits.
    _profile: tempfile::TempDir,
}

/// Private runtime that owns every CDP connection.
pub fn runtime() -> Result<&'static Runtime, String> {
    static RT: OnceLock<Result<Runtime, String>> = OnceLock::new();
    RT.get_or_init(|| {
        Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("browser-cdp")
            .enable_all()
            .build()
            .map_err(|e| format!("browser runtime: {e}"))
    })
    .as_ref()
    .map_err(Clone::clone)
}

/// CDP returns headers with their original casing; callers audit lower-case names.
pub fn lower_headers(raw: &Value) -> Value {
    let map = raw.as_object().map(|m| {
        m.iter()
            .map(|(k, v)| (k.to_lowercase(), v.clone()))
            .collect::<serde_json::Map<_, _>>()
    });
    Value::Object(map.unwrap_or_default())
}

impl BrowserProc {
    pub async fn start(headless: bool) -> Result<Self, String> {
        runtime()?
            .spawn(launch(headless))
            .await
            .map_err(|e| format!("browser launch task: {e}"))?
    }

    /// False once the CDP connection is gone (browser quit or crashed).
    pub fn is_alive(&self) -> bool {
        self.tasks.first().is_some_and(|t| !t.is_finished())
    }

    pub async fn shutdown(mut self) {
        let _ = tokio::time::timeout(Duration::from_secs(5), self.browser.close()).await;
        let _ = tokio::time::timeout(Duration::from_secs(5), self.browser.wait()).await;
        let _ = self.browser.kill().await;
        for t in &self.tasks {
            t.abort();
        }
    }
}

fn build_config(headless: bool, profile: &std::path::Path) -> Result<BrowserConfig, String> {
    let exe = resolve_browser()?;
    let cfg = BrowserConfig::builder()
        .chrome_executable(exe)
        .user_data_dir(profile)
        .window_size(1366, 768)
        .viewport(None)
        .launch_timeout(Duration::from_secs(30))
        .arg(("disable-blink-features", "AutomationControlled"));
    let cfg = if headless {
        cfg.new_headless_mode()
    } else {
        cfg.with_head()
    };
    cfg.build()
}

async fn launch(headless: bool) -> Result<BrowserProc, String> {
    let profile = tempfile::tempdir().map_err(|e| format!("browser profile dir: {e}"))?;
    let config = build_config(headless, profile.path())?;
    let (browser, mut handler) = Browser::launch(config)
        .await
        .map_err(|e| format!("launch browser: {e}"))?;
    let handler_task = tokio::spawn(async move { while handler.next().await.is_some() {} });
    let page = browser
        .new_page("about:blank")
        .await
        .map_err(|e| format!("open page: {e}"))?;
    let mut proc = BrowserProc {
        page,
        nav: Arc::new(Mutex::new(NavInfo::default())),
        browser,
        tasks: vec![handler_task],
        _profile: profile,
    };
    prepare_page(&mut proc, headless).await?;
    Ok(proc)
}

/// Stealth script, UA fix-up and main-frame response tracking.
async fn prepare_page(proc: &mut BrowserProc, headless: bool) -> Result<(), String> {
    let page = proc.page.clone();
    let err = |what: &str, e: chromiumoxide::error::CdpError| format!("{what}: {e}");
    page.evaluate_on_new_document(STEALTH_JS)
        .await
        .map_err(|e| err("stealth script", e))?;
    if headless {
        if let Ok(ua) = proc.browser.user_agent().await {
            let _ = page
                .set_user_agent(ua.replace("HeadlessChrome", "Chrome"))
                .await;
        }
    }
    page.execute(NetworkEnable::default())
        .await
        .map_err(|e| err("enable network", e))?;
    let main = page.mainframe().await.ok().flatten();
    let mut events = page
        .event_listener::<EventResponseReceived>()
        .await
        .map_err(|e| err("response listener", e))?;
    let nav = proc.nav.clone();
    proc.tasks.push(tokio::spawn(async move {
        while let Some(ev) = events.next().await {
            if ev.r#type != ResourceType::Document || (main.is_some() && ev.frame_id != main) {
                continue;
            }
            if let Ok(mut n) = nav.lock() {
                n.status = Some(ev.response.status);
                n.headers = lower_headers(ev.response.headers.inner());
            }
        }
    }));
    Ok(())
}

impl NavInfo {
    pub fn snapshot(&self) -> (Value, Value) {
        let status = self.status.map_or(Value::Null, |s| json!(s));
        let headers = if self.headers.is_null() {
            json!({})
        } else {
            self.headers.clone()
        };
        (status, headers)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headers_are_lowercased_for_security_audit() {
        let h = lower_headers(&json!({"Content-Security-Policy": "x", "X-Frame-Options": "DENY"}));
        assert_eq!(h["content-security-policy"], "x");
        assert!(h.get("X-Frame-Options").is_none());
        assert_eq!(lower_headers(&Value::Null), json!({}));
    }

    #[test]
    fn nav_snapshot_defaults_to_null_status_empty_headers() {
        let (s, h) = NavInfo::default().snapshot();
        assert!(s.is_null());
        assert_eq!(h, json!({}));
    }

    #[test]
    fn stealth_script_covers_required_surfaces() {
        for needle in ["webdriver", "languages", "plugins", "window.chrome"] {
            assert!(STEALTH_JS.contains(needle), "missing {needle}");
        }
    }
}
