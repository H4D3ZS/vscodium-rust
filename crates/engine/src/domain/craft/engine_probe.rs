//! [`SiteProbe`] backed by craft-anything's engine, called in-process (its library crates only:
//! `craft-anything-engine`, `-platform`, `-evidence`; never its MCP server or egui app).
//!
//! Clean room: the session is never put in Deep mode and the original's HTML is not kept, so the
//! builder only sees pictures and a layout/design blueprint.

use super::probe::{SiteProbe, Source};
use craft_anything_engine::tools::web_common::{decode_png, perceptual_similarity};
use craft_anything_engine::{CallOptions, Caller, Engine, Session, Settings};
use craft_anything_platform::serve::serve_dir;
use serde_json::json;
use std::path::Path;

pub struct EngineProbe {
    engine: Engine,
}

impl EngineProbe {
    pub fn new() -> Self {
        let settings = Settings {
            deep_mode: false,
            ..Settings::default()
        };
        Self {
            engine: Engine::new(Session::new(settings)),
        }
    }

    /// The user starting a study in the panel (or approving the agent tool) is the consent the
    /// engine asks for before it runs a page's scripts.
    fn call(&self, tool: &str, params: serde_json::Value) -> Result<(), String> {
        let opts =
            CallOptions::new(Caller::Ui).with_consent(craft_anything_engine::Consent::Granted);
        self.engine
            .call(tool, params, opts)
            .map(|_| ())
            .map_err(|e| format!("{tool}: {}", e.message))
    }

    fn photograph(&self, url: &str, out: &Path, widths: &[u32]) -> Result<(), String> {
        self.call("web_site_open", json!({"url": url, "settle_ms": 1200}))?;
        let params = json!({
            "output_directory": out.display().to_string(),
            "widths": widths,
            "include_html": false,
            "noise_pass": true,
        });
        let result = self.call("web_site_capture", params);
        let _ = self.call("web_site_close", json!({}));
        result
    }
}

impl Default for EngineProbe {
    fn default() -> Self {
        Self::new()
    }
}

impl SiteProbe for EngineProbe {
    fn capture(&self, source: &Source, out: &Path, widths: &[u32]) -> Result<(), String> {
        match source {
            Source::Url(url) => self.photograph(url, out, widths),
            Source::Dir(dir) => {
                // Serve the build on loopback only for the length of the capture.
                let server = serve_dir(dir)
                    .map_err(|e| format!("could not serve {}: {e}", dir.display()))?;
                self.photograph(&server.url(), out, widths)
            }
        }
    }

    fn similarity(&self, original: &Path, built: &Path) -> Result<f64, String> {
        let read = |p: &Path| {
            let bytes = std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?;
            decode_png(&bytes).map_err(|e| format!("{}: {}", p.display(), e.message))
        };
        let (a, b) = (read(original)?, read(built)?);
        if (a.width, a.height) != (b.width, b.height) {
            // Pages of different height can't be compared pixel for pixel: pad the shorter one.
            return Ok(perceptual_similarity(&pad(&a, b.height), &pad(&b, a.height)) * 100.0);
        }
        Ok(perceptual_similarity(&a, &b) * 100.0)
    }
}

/// Extends a picture with white rows down to `height` (no-op when it is already that tall).
fn pad(
    img: &craft_anything_engine::tools::web_common::Image,
    height: u32,
) -> craft_anything_engine::tools::web_common::Image {
    let mut out = craft_anything_engine::tools::web_common::Image {
        width: img.width,
        height: img.height.max(height),
        rgba: img.rgba.clone(),
    };
    out.rgba
        .resize(out.width as usize * out.height as usize * 4, 255);
    out
}
