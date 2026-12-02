//! The browser action set (`navigate`, `content`, `click`, ...) over CDP.
//!
//! Result shapes match what the agent tools already consume.
use super::session::BrowserProc;
use base64::Engine as _;
use chromiumoxide::cdp::browser_protocol::network::CookieParam;
use chromiumoxide::cdp::browser_protocol::page::CaptureScreenshotFormat;
use chromiumoxide::cdp::js_protocol::runtime::EvaluateParams;
use chromiumoxide::page::ScreenshotParams;
use chromiumoxide::{Element, Page};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

const TEXT_LIMIT: usize = 8000;
const BODY_TEXT_JS: &str = "document.body ? document.body.innerText.slice(0, 8000) : ''";
const LINKS_JS: &str = "Array.from(document.querySelectorAll('a')).slice(0, 300).map(e => ({text: (e.innerText || '').trim().slice(0, 120), href: e.href}))";
const FORMS_JS: &str = r#"Array.from(document.querySelectorAll('form')).map(f => ({
  action: f.action,
  method: (f.getAttribute('method') || 'get').toLowerCase(),
  inputs: Array.from(f.querySelectorAll('input,textarea,select')).map(i => ({name: i.name, type: (i.type || i.tagName.toLowerCase()), id: i.id}))
}))"#;

type Res = Result<Value, String>;

fn s<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

fn arg_str<'a>(args: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|k| args.get(*k).and_then(Value::as_str))
}

fn need<'a>(args: &'a Value, keys: &[&str]) -> Result<&'a str, String> {
    arg_str(args, keys).ok_or_else(|| format!("missing '{}'", keys[0]))
}

fn timeout_ms(args: &Value, default: u64) -> Duration {
    Duration::from_millis(
        args.get("timeout")
            .and_then(Value::as_u64)
            .unwrap_or(default),
    )
}

/// Evaluate an expression (awaiting promises) and return its JSON value.
pub async fn eval_value(page: &Page, expression: &str) -> Res {
    let params = EvaluateParams::builder()
        .expression(expression)
        .await_promise(true)
        .return_by_value(true)
        .build()
        .map_err(s)?;
    let result = page.evaluate(params).await.map_err(s)?;
    Ok(result.value().cloned().unwrap_or(Value::Null))
}

/// Poll for `selector` until `wait` elapses (pages render asynchronously).
async fn find(page: &Page, selector: &str, wait: Duration) -> Result<Element, String> {
    let deadline = Instant::now() + wait;
    loop {
        match page.find_element(selector).await {
            Ok(el) => return Ok(el),
            Err(e) if Instant::now() >= deadline => {
                return Err(format!("selector '{selector}' not found: {e}"));
            }
            Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
        }
    }
}

pub async fn screenshot_png(page: &Page, full_page: bool) -> Result<Vec<u8>, String> {
    let params = ScreenshotParams::builder()
        .format(CaptureScreenshotFormat::Png)
        .full_page(full_page)
        .build();
    page.screenshot(params).await.map_err(s)
}

async fn navigate(p: &BrowserProc, args: &Value) -> Res {
    let url = need(args, &["url"])?;
    if let Ok(mut n) = p.nav.lock() {
        *n = Default::default();
    }
    let wait = timeout_ms(args, 45_000);
    tokio::time::timeout(wait, p.page.goto(url))
        .await
        .map_err(|_| format!("navigation to {url} timed out"))?
        .map_err(s)?;
    tokio::task::yield_now().await;
    let (status, headers) = p.nav.lock().map(|n| n.snapshot()).map_err(s)?;
    Ok(json!({
        "url": p.page.url().await.map_err(s)?.unwrap_or_else(|| url.to_string()),
        "status": status,
        "headers": headers,
        "title": p.page.get_title().await.map_err(s)?.unwrap_or_default(),
    }))
}

async fn content(p: &BrowserProc) -> Res {
    let text = eval_value(&p.page, BODY_TEXT_JS)
        .await
        .unwrap_or(Value::Null);
    let text: String = text
        .as_str()
        .unwrap_or("")
        .chars()
        .take(TEXT_LIMIT)
        .collect();
    let (status, headers) = p.nav.lock().map(|n| n.snapshot()).map_err(s)?;
    Ok(json!({
        "url": p.page.url().await.map_err(s)?.unwrap_or_default(),
        "title": p.page.get_title().await.map_err(s)?.unwrap_or_default(),
        "html": p.page.content().await.map_err(s)?,
        "text": text,
        "status": status,
        "headers": headers,
    }))
}

async fn click(p: &BrowserProc, args: &Value) -> Res {
    let sel = need(args, &["selector"])?;
    let el = find(&p.page, sel, timeout_ms(args, 8_000)).await?;
    el.click().await.map_err(s)?;
    let url = p.page.url().await.map_err(s)?;
    Ok(json!({ "clicked": sel, "url": url }))
}

/// Set a field's value the way a user edit would (native setter + input/change events).
fn fill_js(value: &str) -> Result<String, String> {
    let v = serde_json::to_string(value).map_err(s)?;
    Ok(format!(
        r#"function() {{
  const v = {v};
  this.focus();
  const proto = this instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype
    : this instanceof HTMLInputElement ? HTMLInputElement.prototype : null;
  const set = proto && Object.getOwnPropertyDescriptor(proto, 'value').set;
  if (this.isContentEditable) {{ this.textContent = v; }}
  else if (set) {{ set.call(this, v); }}
  else {{ this.value = v; }}
  this.dispatchEvent(new Event('input', {{bubbles: true}}));
  this.dispatchEvent(new Event('change', {{bubbles: true}}));
}}"#
    ))
}

async fn fill(p: &BrowserProc, args: &Value) -> Res {
    let sel = need(args, &["selector"])?;
    // The agent tool sends `value`; older callers send `text`.
    let value = arg_str(args, &["value", "text"]).unwrap_or("");
    let el = find(&p.page, sel, timeout_ms(args, 8_000)).await?;
    el.call_js_fn(fill_js(value)?, false).await.map_err(s)?;
    Ok(json!({ "filled": sel }))
}

async fn press(p: &BrowserProc, args: &Value) -> Res {
    let key = arg_str(args, &["key"]).unwrap_or("Enter");
    let target = match p.page.find_element(":focus").await {
        Ok(el) => el,
        Err(_) => p.page.find_element("body").await.map_err(s)?,
    };
    target.press_key(key).await.map_err(s)?;
    Ok(json!({ "pressed": key, "url": p.page.url().await.map_err(s)? }))
}

async fn add_cookies(p: &BrowserProc, args: &Value) -> Res {
    let raw = args
        .get("cookies")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let cookies: Vec<CookieParam> = raw
        .into_iter()
        .filter_map(|mut c| {
            // Playwright uses expires:-1 for session cookies; CDP wants it absent.
            if c.get("expires")
                .and_then(Value::as_f64)
                .is_some_and(|e| e <= 0.0)
            {
                c.as_object_mut()?.remove("expires");
            }
            serde_json::from_value(c).ok()
        })
        .collect();
    let added = cookies.len();
    if added > 0 {
        p.page.set_cookies(cookies).await.map_err(s)?;
    }
    Ok(json!({ "added": added }))
}

/// Crafted request issued from the page, so it carries the page's cookies/origin.
async fn http(p: &BrowserProc, args: &Value) -> Res {
    let url = need(args, &["url"])?;
    let opts = json!({
        "method": arg_str(args, &["method"]).unwrap_or("GET").to_uppercase(),
        "headers": args.get("headers").cloned().unwrap_or_else(|| json!({})),
        "body": args.get("data").map(|d| d.as_str().map_or_else(|| d.to_string(), str::to_string)),
        "credentials": "include",
    });
    let script = format!(
        "fetch({}, {}).then(async r => ({{status: r.status, headers: Object.fromEntries(r.headers), body: (await r.text()).slice(0, 12000)}}))",
        json!(url),
        opts
    );
    eval_value(&p.page, &script).await
}

/// Dispatch one protocol action (`open`/`close` are handled by the state).
pub async fn run(p: &BrowserProc, action: &str, args: &Value) -> Res {
    match action {
        "navigate" => navigate(p, args).await,
        "content" => content(p).await,
        "screenshot" => {
            let png = screenshot_png(&p.page, args["full_page"].as_bool().unwrap_or(false)).await?;
            let b64 = base64::engine::general_purpose::STANDARD.encode(png);
            Ok(json!({ "screenshot": b64 }))
        }
        "click" => click(p, args).await,
        "fill" => fill(p, args).await,
        "press" => press(p, args).await,
        "eval" => Ok(json!({ "value": eval_value(&p.page, need(args, &["script"])?).await? })),
        "links" => Ok(json!({ "links": eval_value(&p.page, LINKS_JS).await? })),
        "forms" => Ok(json!({ "forms": eval_value(&p.page, FORMS_JS).await? })),
        "cookies" => {
            let c = p.page.get_cookies().await.map_err(s)?;
            Ok(json!({ "cookies": serde_json::to_value(c).map_err(s)? }))
        }
        "add_cookies" => add_cookies(p, args).await,
        "http" => http(p, args).await,
        other => Err(format!("unknown action: {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fill_js_escapes_the_value_as_a_json_string() {
        let js = fill_js("a\"b</script>\n").unwrap();
        assert!(js.contains(r#"const v = "a\"b</script>\n";"#));
    }

    #[test]
    fn arg_helpers_prefer_first_key_and_report_missing() {
        let a = json!({"text": "t", "value": "v"});
        assert_eq!(arg_str(&a, &["value", "text"]), Some("v"));
        assert_eq!(
            need(&json!({}), &["selector"]).unwrap_err(),
            "missing 'selector'"
        );
    }
}
