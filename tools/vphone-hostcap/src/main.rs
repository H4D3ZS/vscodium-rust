//! vphone-hostcap: a fast screenshot source for a vphone guest.
//!
//! Captures the VM's window on the host with ScreenCaptureKit (~35 fps) and
//! serves it in front of vphoned as a transparent proxy: `screen.screenshot`
//! returns the latest host-captured JPEG (reporting the guest's own
//! width/height/scale so the client's tap maths are unchanged); every other RPC
//! is forwarded verbatim to the guest. See README.md.
//!
//!   vphone-hostcap <vm-name> <guest-url> <token> <listen-port>

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("vphone-hostcap needs macOS (ScreenCaptureKit)");
    std::process::exit(1);
}

#[cfg(target_os = "macos")]
fn main() {
    host::run();
}

#[cfg(target_os = "macos")]
mod host {
    use axum::body::Bytes;
    use axum::extract::{Request, State};
    use axum::http::StatusCode;
    use axum::response::{IntoResponse, Response};
    use axum::Router;
    use base64::Engine;
    use screencapturekit::prelude::*;
    use screencapturekit::screenshot_manager::{CGImageExt, SCScreenshotManager};
    use serde_json::{json, Value};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGMainDisplayID() -> u32;
    }

    struct App {
        guest_url: String,
        token: String,
        /// Guest pixel size and point->pixel scale, reported back to clients.
        width: u64,
        height: u64,
        scale: u64,
        frame: Mutex<Vec<u8>>,
        http: reqwest::Client,
    }

    pub fn run() {
        let args: Vec<String> = std::env::args().collect();
        if args.len() < 5 {
            eprintln!("usage: vphone-hostcap <vm-name> <guest-url> <token> <port>");
            std::process::exit(64);
        }
        let (vm, guest_url, token) = (args[1].clone(), args[2].trim_end_matches('/').to_string(), args[3].clone());
        let port: u16 = args[4].parse().unwrap_or(38300);
        // Touching CoreGraphics opens the WindowServer connection ScreenCaptureKit needs.
        unsafe { CGMainDisplayID() };

        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("tokio runtime");
        let http = reqwest::Client::new();
        let scale = 3;
        // Guest point-space, so synthesized screenshots report the same
        // width/height/scale the client already maps taps against.
        let (mut w, mut h) = (1290, 2796);
        let probe = json!({"id": 1, "method": "device.screen", "params": {}});
        if let Ok((200, body)) = rt.block_on(forward(&http, &guest_url, &token, "/v1/rpc", probe.to_string().into_bytes())) {
            if let Ok(v) = serde_json::from_slice::<Value>(&body) {
                w = v["result"]["width"].as_u64().map_or(w, |x| x * scale);
                h = v["result"]["height"].as_u64().map_or(h, |x| x * scale);
            }
        }
        let app = Arc::new(App { guest_url, token, width: w, height: h, scale, frame: Mutex::new(Vec::new()), http });

        let a = app.clone();
        std::thread::spawn(move || capture_loop(&vm, &a));

        let router = Router::new().fallback(handle).with_state(app.clone());
        rt.block_on(async {
            let l = tokio::net::TcpListener::bind(("0.0.0.0", port)).await.unwrap_or_else(|e| {
                eprintln!("listen failed: {e}");
                std::process::exit(1)
            });
            eprintln!("vphone-hostcap: serving on :{port}, guest={}, guest-points={}x{}", app.guest_url, w / scale, h / scale);
            let _ = axum::serve(l, router).await;
        });
    }

    /// Find the VM window (portrait, >400pt tall, owned by `vm`) and keep the
    /// latest frame as a JPEG. Retries forever; the window may not exist yet.
    fn capture_loop(vm: &str, app: &App) {
        loop {
            if capture_window(vm, app).is_none() {
                std::thread::sleep(Duration::from_millis(500));
            }
        }
    }

    fn capture_window(vm: &str, app: &App) -> Option<()> {
        let content = SCShareableContent::get().ok()?;
        let win = content.windows().into_iter().find(|w| {
            let f = w.frame();
            w.owning_application().is_some_and(|a| a.application_name() == vm) && f.size.height > f.size.width && f.size.height > 400.0
        })?;
        let f = win.frame();
        let filter = SCContentFilter::create().with_window(&win).build().ok()?;
        let cfg = SCStreamConfiguration::new().with_width((f.size.width * 2.0) as u32).with_height((f.size.height * 2.0) as u32).with_shows_cursor(false);
        loop {
            let img = SCScreenshotManager::capture_image(&filter, &cfg).ok()?;
            let rgba = img.rgba_data().ok()?;
            let mut jpeg = Vec::new();
            let enc = jpeg_encoder::Encoder::new(&mut jpeg, 60);
            enc.encode(&rgba, img.width() as u16, img.height() as u16, jpeg_encoder::ColorType::Rgba).ok()?;
            *app.frame.lock().unwrap() = jpeg;
        }
    }

    /// POST `body` to the guest at `path` with the bearer token.
    async fn forward(http: &reqwest::Client, guest: &str, token: &str, path: &str, body: Vec<u8>) -> Result<(u16, Bytes), reqwest::Error> {
        let r = http.post(format!("{guest}{path}")).bearer_auth(token).header("content-type", "application/json").body(body).send().await?;
        Ok((r.status().as_u16(), r.bytes().await?))
    }

    fn json_response(status: u16, body: impl Into<axum::body::Body>) -> Response {
        let code = StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY);
        (code, [("content-type", "application/json")], body.into()).into_response()
    }

    async fn handle(State(app): State<Arc<App>>, req: Request) -> Response {
        let path = req.uri().path_and_query().map_or("/", |p| p.as_str()).to_string();
        let Ok(body) = axum::body::to_bytes(req.into_body(), 64 * 1024 * 1024).await else {
            return json_response(413, "{}");
        };
        if path == "/v1/rpc" && String::from_utf8_lossy(&body).contains("\"screen.screenshot\"") {
            let frame = app.frame.lock().unwrap().clone();
            if frame.is_empty() {
                return json_response(503, r#"{"error":"no frame yet"}"#);
            }
            let data = base64::engine::general_purpose::STANDARD.encode(frame);
            let out = json!({"id": null, "type": "response", "result": {
                "data": data, "width": app.width, "height": app.height,
                "coordinate_scale": app.scale, "mime_type": "image/jpeg"}});
            return json_response(200, out.to_string());
        }
        match forward(&app.http, &app.guest_url, &app.token, &path, body.to_vec()).await {
            Ok((status, d)) => json_response(status, d),
            Err(_) => json_response(502, Bytes::new()),
        }
    }
}
