use crate::state::HadesNativeState;
use crate::theme::Theme;
use crate::HadesAppView;
use gpui_kit::gpui::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InferenceStatus {
    Connected,
    Checking,
    Disconnected,
}

impl InferenceStatus {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Connected => "Connected",
            Self::Checking => "Checking...",
            Self::Disconnected => "Disconnected",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct InferenceModelInfo {
    pub id: String,
    pub provider: String,
    pub size_gb: f32,
    pub quant: String,
    pub context_length: usize,
    pub is_active: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct InferenceHealthState {
    pub visible: bool,
    pub backend: String,
    pub status: InferenceStatus,
    pub endpoint: String,
    pub(crate) lemonade_endpoint: String,
    pub latency_ms: Option<u64>,
    pub throughput_tps: Option<f32>,
    pub vram_used_mb: u64,
    pub vram_total_mb: u64,
    pub kv_cache_pct: f32,
    pub probing: bool,
    pub models: Vec<InferenceModelInfo>,
    /// Setup findings from the last probe — see `domain::services::readiness`.
    pub readiness: Vec<::engine::domain::services::readiness::Check>,
    /// `last_use` from the previous health poll. The tool-call deadlock is only
    /// identifiable as "busy *and* this value has not moved", so one sample is
    /// not enough.
    pub last_use_seen: Option<String>,
}

impl Default for InferenceHealthState {
    fn default() -> Self {
        Self {
            visible: false,
            backend: "Local".to_string(),
            status: InferenceStatus::Checking,
            endpoint: "http://127.0.0.1:13305".to_string(),
            lemonade_endpoint: std::env::var("LEMONADE_URL")
                .ok()
                .filter(|url| !url.trim().is_empty())
                .unwrap_or_else(|| "http://127.0.0.1:13305".to_string()),
            latency_ms: None,
            throughput_tps: None,
            vram_used_mb: 0,
            vram_total_mb: 0,
            kv_cache_pct: 0.0,
            probing: false,
            models: Vec::new(),
            readiness: Vec::new(),
            last_use_seen: None,
        }
    }
}

impl InferenceHealthState {
    pub fn toggle_visibility(&mut self) {
        self.visible = !self.visible;
    }

    pub fn select_model(&mut self, model_id: &str) {
        let mut matched = false;
        let mid_lower = model_id.to_lowercase();
        let is_mid_bonsai = mid_lower.contains("bonsai") || mid_lower.contains("ternary") || mid_lower.contains("hikari");
        for m in &mut self.models {
            let id_lower = m.id.to_lowercase();
            let is_id_bonsai = id_lower.contains("bonsai") || id_lower.contains("ternary") || id_lower.contains("hikari");
            m.is_active = m.id == model_id
                || id_lower == mid_lower
                || (is_mid_bonsai && is_id_bonsai)
                || (mid_lower.contains("qwen3.8") && id_lower.contains("qwen3.8"))
                || (mid_lower.contains("qwen3.5") && id_lower.contains("qwen3.5"))
                || (mid_lower.contains("escha") && id_lower.contains("escha"))
                || (mid_lower.contains("embed") && id_lower.contains("embed"));
            if m.is_active {
                matched = true;
                if is_id_bonsai {
                    m.provider = "kortex".to_string();
                }
            }
        }
        if !matched {
            for m in &mut self.models {
                m.is_active = false;
            }
            let provider = if model_id.contains("ModelScope") {
                "modelscope".to_string()
            } else if model_id.contains("Claude") || model_id.contains("Gemini") || model_id.contains("GPT") {
                "cloud-byok".to_string()
            } else if is_mid_bonsai {
                "kortex".to_string()
            } else {
                "lemonade".to_string()
            };
            self.models.push(InferenceModelInfo {
                id: model_id.to_string(),
                provider,
                size_gb: if is_mid_bonsai { 7.16 } else { 0.0 },
                quant: if is_mid_bonsai { "Q2_0 (1.58-bit)".to_string() } else { "Active".to_string() },
                context_length: 32768,
                is_active: true,
            });
        }
    }

    pub fn active_model(&self) -> Option<&InferenceModelInfo> {
        self.models.iter().find(|m| m.is_active)
    }

    pub fn active_model_name(&self) -> String {
        self.active_model()
            .map(|m| m.id.clone())
            .unwrap_or_else(|| "No model loaded".to_string())
    }

    /// Blocking probe — call from a background thread, then push result via apply_fetched_models.
    /// Returns (latency_ms, models) or an error string.
    pub fn fetch_models_blocking(endpoint: &str) -> Result<(u64, Vec<InferenceModelInfo>), String> {
        use std::time::Instant;

        let t0 = Instant::now();
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(4))
            .build()
            .map_err(|e| format!("client build: {e}"))?;

        // Try both path prefixes — older Lemonade builds use /v1/, newer use /api/v1/
        let urls = [
            format!("{}/api/v1/models", endpoint.trim_end_matches('/')),
            format!("{}/v1/models", endpoint.trim_end_matches('/')),
        ];

        let mut last_err = String::from("no url tried");
        for url in &urls {
            match client.get(url).send().and_then(reqwest::blocking::Response::error_for_status)
                .and_then(|resp| resp.json::<serde_json::Value>())
            {
                Ok(body) => {
                    let latency_ms = t0.elapsed().as_millis() as u64;
                    let Some(data) = body.get("data").and_then(|d| d.as_array())
                        .or_else(|| body.as_array())
                    else {
                        last_err = format!("{url}: response did not contain a model list");
                        continue;
                    };

                    let models: Vec<InferenceModelInfo> = data.iter().filter_map(|m| {
                        let id = m.get("id").and_then(|v| v.as_str())?.to_string();
                        let quant = if id.contains("IQ4_XS") { "IQ4_XS (imatrix)" }
                            else if id.contains("IQ3_XXS") { "IQ3_XXS" }
                            else if id.contains("Q4_K_M") { "Q4_K_M" }
                            else if id.contains("Q5_K_M") { "Q5_K_M" }
                            else if id.contains("Q8_0") || id.contains("Q8") { "Q8_0" }
                            else if id.contains("W2-ROCmFP2") { "W2-ROCmFP2" }
                            else if id.contains("F16") { "F16" }
                            else { "GGUF" };

                        let size_gb: f32 = m.get("size")
                            .and_then(|v| v.as_f64())
                            .map(|b| b as f32 / 1_073_741_824.0)
                            .unwrap_or(0.0);

                        let context_length: usize = m.get("context_window")
                            .or_else(|| m.get("context_length"))
                            .or_else(|| m.get("max_context"))
                            .and_then(|v| v.as_u64())
                            .map(|v| v as usize)
                            .unwrap_or(32768);

                        Some(InferenceModelInfo {
                            id,
                            provider: String::new(),
                            size_gb,
                            quant: quant.to_string(),
                            context_length,
                            is_active: false,
                        })
                    }).collect();

                    return Ok((latency_ms, models));
                }
                Err(e) => {
                    last_err = format!("{url}: {e}");
                    continue;
                }
            }
        }
        Err(last_err)
    }


    /// Apply a freshly fetched model list. Preserves the current active selection.
    pub fn apply_fetched_models(&mut self, latency_ms: u64, mut fetched: Vec<InferenceModelInfo>) {
        let active_id = self.active_model().map(|m| m.id.clone());

        // Mark the currently active model
        for m in &mut fetched {
            m.provider = self.backend.to_ascii_lowercase();
            if let Some(ref aid) = active_id {
                let aid_lc = aid.to_lowercase();
                let mid_lc = m.id.to_lowercase();
                m.is_active = m.id == *aid
                    || mid_lc == aid_lc
                    || (aid_lc.contains("27b") && mid_lc.contains("27b"))
                    || (aid_lc.contains("qwen3.8") && mid_lc.contains("qwen3.8"))
                    || (aid_lc.contains("escha") && mid_lc.contains("escha"));
            }
        }

        // If nothing matched, mark first as active
        if !fetched.is_empty() && !fetched.iter().any(|m| m.is_active) {
            fetched[0].is_active = true;
        }

        self.models = fetched;
        self.latency_ms = Some(latency_ms);
        self.status = InferenceStatus::Connected;
        self.probing = false;
        // Resident model weight footprint, in MB, derived from the live listing.
        self.vram_used_mb = self
            .active_model()
            .map(|m| (m.size_gb * 1024.0) as u64)
            .unwrap_or(0);
    }

    pub fn refresh_probe(&mut self) {
        self.probing = true;
        self.status = InferenceStatus::Checking;
    }

    /// `(is_busy, last_use)` from the health endpoint, when it has one.
    ///
    /// Blocking and short: called from the same worker that fetches the model
    /// list, never from a render tick.
    pub fn fetch_health_blocking(endpoint: &str) -> Option<(bool, Option<String>)> {
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(3))
            .build()
            .ok()?;
        let root = endpoint.trim_end_matches('/');
        for path in ["/api/v1/health", "/health"] {
            if let Ok(resp) = client.get(format!("{root}{path}")).send() {
                if let Ok(body) = resp.json::<serde_json::Value>() {
                    let is_busy = body
                        .get("is_busy")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    // `last_use` is a timestamp whose shape varies by build, so
                    // it is compared as text rather than parsed.
                    let last_use = body
                        .get("last_use")
                        .map(|v| v.to_string())
                        .filter(|s| s != "null");
                    return Some((is_busy, last_use));
                }
            }
        }
        None
    }

    /// Re-run the setup checks from what the probe found.
    pub fn update_readiness(
        &mut self,
        reachable: bool,
        error: Option<String>,
        health: Option<(bool, Option<String>)>,
        workspace_open: bool,
    ) {
        use ::engine::domain::services::readiness::{evaluate, Facts};

        let (is_busy, last_use) = match health {
            Some((b, l)) => (Some(b), l),
            None => (None, None),
        };
        // Frozen only counts when there *was* a previous sample to compare to,
        // or the very first poll of a busy server would look wedged.
        let frozen = match (&self.last_use_seen, &last_use) {
            (Some(prev), Some(now)) => prev == now,
            _ => false,
        };
        self.last_use_seen = last_use;

        self.readiness = evaluate(&Facts {
            endpoint: self.endpoint.clone(),
            server_reachable: Some(reachable),
            error,
            models: self.models.iter().map(|m| m.id.clone()).collect(),
            context_length: self.active_model().map(|m| m.context_length),
            is_busy,
            last_use_unchanged_while_busy: frozen,
            workspace_open,
        });
    }
}


fn render_header(
    theme: &Theme,
    health: &InferenceHealthState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let status_color = match health.status {
        InferenceStatus::Connected => rgb(0x10b981),
        InferenceStatus::Checking => rgb(0xf59e0b),
        InferenceStatus::Disconnected => rgb(0xf43f5e),
    };
    let probing = health.probing;
    let title = format!("{} Health", health.backend);

    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_2()
        .flex_shrink_0()
        .pb_2()
        .border_b_1()
        .border_color(theme.border_subtle)
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .w(px(10.0))
                        .h(px(10.0))
                        .rounded_full()
                        .bg(status_color),
                )
                .child(div().font_weight(FontWeight::BOLD).text_sm().truncate().child(title)),
        )
        .child(
                    div()
                        .cursor_pointer()
                        .flex_shrink_0()
                        .px_2()
                        .py_0p5()
                        .bg(theme.bg_editor)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .rounded(px(4.0))
                        .text_xs()
                        .text_color(theme.text_primary)
                        .hover(|s| s.bg(theme.bg_hover))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _event, _window, _cx| {
                                this.request_inference_probe();
                            }),
                        )
                        .child(if probing {
                            "Probing..."
                        } else {
                            "Refresh Probe"
                        }),
        )
        .child(
            div()
                .cursor_pointer()
                .px_1p5()
                .py_0p5()
                .rounded(px(4.0))
                .text_color(theme.text_muted)
                .hover(|s| s.bg(theme.bg_hover).text_color(theme.text_primary))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _event, _window, cx| {
                        this.state.inference_health.visible = false;
                        cx.notify();
                    }),
                )
                .child("×"),
        )
}

fn render_status_metrics(theme: &Theme, health: &InferenceHealthState) -> impl IntoElement {
    let status_color = match health.status {
        InferenceStatus::Connected => rgb(0x10b981),
        InferenceStatus::Checking => rgb(0xf59e0b),
        InferenceStatus::Disconnected => rgb(0xf43f5e),
    };

    let latency_display = health
        .latency_ms
        .map(|v| format!("{v} ms"))
        .unwrap_or_else(|| "—".to_string());
    let latency_color = match health.latency_ms {
        Some(v) if v < 100 => rgb(0x10b981),
        Some(v) if v < 300 => rgb(0xf59e0b),
        Some(_) => rgb(0xf43f5e),
        None => theme.text_muted,
    };

    let endpoint_url = health.endpoint.clone();
    let status_label = health.status.label().to_string();
    let tps_display = health
        .throughput_tps
        .map(|v| format!("{v:.1} tokens/s"))
        .unwrap_or_else(|| "—".to_string());
    let vram_used = health.vram_used_mb;
    let vram_total = health.vram_total_mb;
    let vram_pct = if vram_total > 0 {
        ((vram_used as f32 / vram_total as f32) * 100.0).round() as u32
    } else {
        0
    };
    let vram_display = if vram_total > 0 {
        format!("VRAM: {} / {} MB", vram_used, vram_total)
    } else {
        "VRAM: not detected".to_string()
    };
    let kv_pct = health.kv_cache_pct.round() as u32;

    div()
        .flex()
        .flex_col()
        .gap_1p5()
        .bg(theme.bg_editor)
        .p_2p5()
        .rounded(px(6.0))
        .border_1()
        .border_color(theme.border_subtle)
        // Row 1: Connection Status & Endpoint
        .child(
            div()
                .flex()
                .justify_between()
                .items_center()
                .text_xs()
                .child(div().text_color(theme.text_muted).child("Status"))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(status_color)
                        .child(status_label),
                ),
        )
        .child(
            div()
                .flex()
                .justify_between()
                .items_center()
                .text_xs()
                .gap_2()
                .child(div().flex_shrink_0().text_color(theme.text_muted).child("Endpoint"))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_family("monospace")
                        .text_color(theme.text_muted)
                        .child(endpoint_url),
                ),
        )
        // Row 2: Latency & Throughput
        .child(
            div()
                .flex()
                .justify_between()
                .items_center()
                .text_xs()
                .child(div().text_color(theme.text_muted).child("Latency / Ping"))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(latency_color)
                        .child(latency_display),
                ),
        )
        .child(
            div()
                .flex()
                .justify_between()
                .items_center()
                .text_xs()
                .child(div().text_color(theme.text_muted).child("Throughput"))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(0x38bdf8))
                        .child(tps_display),
                ),
        )
        // Row 3: VRAM bar
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .pt_1()
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .text_xs()
                        .child(
                            div()
                                .text_color(theme.text_muted)
                                .child(vram_display),
                        )
                        .child(
                            div()
                                .text_color(theme.text_muted)
                                .child(format!("{}%", vram_pct)),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(4.0))
                        .bg(rgba(0xffffff15))
                        .rounded(px(2.0))
                        .child(
                            div()
                                .w(px(3.5 * vram_pct as f32))
                                .h_full()
                                .bg(rgb(0x818cf8))
                                .rounded(px(2.0)),
                        ),
                ),
        )
        // Row 4: KV Cache bar
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .text_xs()
                        .child(div().text_color(theme.text_muted).child("KV Cache"))
                        .child(
                            div()
                                .text_color(theme.text_muted)
                                .child(format!("{}%", kv_pct)),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(4.0))
                        .bg(rgba(0xffffff15))
                        .rounded(px(2.0))
                        .child(
                            div()
                                .w(px(3.5 * kv_pct as f32))
                                .h_full()
                                .bg(rgb(0x34d399))
                                .rounded(px(2.0)),
                        ),
                ),
        )
}

fn render_models_section(
    theme: &Theme,
    health: &InferenceHealthState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let models = &health.models;

    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .justify_between()
                .items_center()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.text_muted)
                        .child(format!("AVAILABLE MODELS ({})", models.len())),
                )

        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1p5()
                .children(models.iter().map(|m| {
                    let model_id = m.id.clone();
                    let is_active = m.is_active;
                    let quant_badge = m.quant.clone();
                    let size_label = format!("{:.1} GB", m.size_gb);
                    let ctx_label = format!("{}k", m.context_length / 1024);

                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .p_2()
                        .rounded(px(4.0))
                        .border_1()
                        .border_color(if is_active {
                            theme.accent
                        } else {
                            theme.border_subtle
                        })
                        .bg(if is_active {
                            rgba(0x3b82f61a)
                        } else {
                            theme.bg_editor
                        })
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.bg_hover))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener({
                                let mid = model_id.clone();
                                move |this, _event, _window, cx| {
                                    this.state.inference_health.select_model(&mid);
                                    this.state.models.agent_model = mid.clone();
                                    this.state.status_message =
                                        format!("Activated AI model: {}", mid);
                                    cx.notify();
                                }
                            }),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_0p5()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1p5()
                                        .child(div().w(px(6.0)).h(px(6.0)).rounded_full().bg(
                                            if is_active {
                                                rgb(0x10b981)
                                            } else {
                                                rgba(0xffffff30)
                                            },
                                        ))
                                        .child(
                                            div()
                                                .font_family("monospace")
                                                .text_xs()
                                                .font_weight(if is_active {
                                                    FontWeight::BOLD
                                                } else {
                                                    FontWeight::NORMAL
                                                })
                                                .child(model_id),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .text_xs()
                                        .text_color(theme.text_muted)
                                        .child(div().child(format!("Size: {}", size_label)))
                                        .child(div().child(format!("Context: {}", ctx_label))),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .child(
                                    div()
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded(px(3.0))
                                        .bg(theme.bg_panel)
                                        .border_1()
                                        .border_color(theme.border_subtle)
                                        .text_xs()
                                        .text_color(theme.text_muted)
                                        .child(quant_badge),
                                )
                                .children(is_active.then(|| {
                                    div()
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded(px(3.0))
                                        .bg(rgba(0x10b98125))
                                        .text_xs()
                                        .text_color(rgb(0x10b981))
                                        .font_weight(FontWeight::BOLD)
                                        .child("ACTIVE")
                                })),
                        )
                })),
        )
}

fn render_footer_actions(theme: &Theme, cx: &mut Context<HadesAppView>) -> impl IntoElement {
    div()
        .flex()
        .gap_2()
        .flex_shrink_0()
        .pt_2()
        .border_t_1()
        .border_color(theme.border_subtle)
        .child(
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .py_1p5()
                .rounded(px(4.0))
                .bg(theme.accent)
                .text_color(rgb(0xffffff))
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
                .hover(|s| s.opacity(0.9))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _event, _window, cx| {
                        this.state.settings.category = 2;
                        this.state.settings.item = 4;
                        this.state.settings.search.clear();
                        this.state.editor.active_pane = 0;
                        this.state.layout.focused = crate::domain::layout::FocusedPanel::Editor;
                        this.state.open_settings_tab();
                        this.state.inference_health.visible = false;
                        this.state.status_message = "Opened AI Inference Settings.".to_string();
                        cx.notify();
                    }),
                )
                .child("Configure Backend..."),
        )
        .child(
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .py_1p5()
                .rounded(px(4.0))
                .bg(theme.bg_editor)
                .border_1()
                .border_color(theme.border_subtle)
                .text_color(theme.text_primary)
                .text_xs()
                .cursor_pointer()
                .hover(|s| s.bg(theme.bg_hover))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _event, _window, cx| {
                        this.state.inference_health.visible = false;
                        cx.notify();
                    }),
                )
                .child("Dismiss"),
        )
}


/// Host resources: this process, system RAM, and free space on the workspace
/// volume. Ported from upstream's resource manager, which is the half of
/// "can this machine run this model" that VRAM alone does not answer.
#[derive(Clone, Copy, Default)]
pub struct HostResources {
    pub process_mb: u64,
    pub cpu_pct: f32,
    pub ram_used_gb: u64,
    pub ram_total_gb: u64,
    pub disk_free_gb: Option<u64>,
}

fn resources_slot() -> &'static std::sync::RwLock<HostResources> {
    static R: std::sync::OnceLock<std::sync::RwLock<HostResources>> = std::sync::OnceLock::new();
    R.get_or_init(|| std::sync::RwLock::new(HostResources::default()))
}

pub fn host_resources() -> HostResources {
    resources_slot().read().map(|r| *r).unwrap_or_default()
}

/// Sample host resources off the UI thread. Cheap but not free (sysinfo walks
/// the process table), so the caller rate-limits it.
pub fn sample_host_resources(workspace: std::path::PathBuf) {
    static SAMPLING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if SAMPLING.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    ::engine::event_sink::spawn_detached(async move {
        let monitor = ::engine::infrastructure::performance::PerformanceMonitor::new();
        if let Some(stats) = monitor.get_stats().await {
            let disk = ::engine::system_profile::volume_free_gb(&workspace);
            if let Ok(mut slot) = resources_slot().write() {
                *slot = HostResources {
                    process_mb: stats.memory_mb,
                    cpu_pct: stats.cpu_usage,
                    ram_used_gb: stats.total_ram_gb.saturating_sub(stats.available_ram_gb),
                    ram_total_gb: stats.total_ram_gb,
                    disk_free_gb: disk,
                };
            }
        }
        SAMPLING.store(false, std::sync::atomic::Ordering::SeqCst);
    });
}

/// Setup findings, worst first, each with what to do about it.
///
/// This is the panel that answers "why did my first turn fail" — most often a
/// server started with the default 4096-token context, which otherwise shows up
/// as a confusing error mid-turn rather than as a setup problem. Hidden when
/// everything passes, so a working install is not nagged.
fn render_readiness_section(
    theme: &Theme,
    health: &InferenceHealthState,
) -> Option<impl IntoElement> {
    use ::engine::domain::services::readiness::{ready, summary, Status};

    let checks = &health.readiness;
    if checks.is_empty() || ready(checks) && checks.iter().all(|c| c.status == Status::Ok) {
        return None;
    }

    let color = |s: Status| match s {
        Status::Ok => rgb(0x22c55e),
        Status::Warn => rgb(0xf59e0b),
        Status::Fail => rgb(0xef4444),
    };

    Some(
        div()
            .flex()
            .flex_col()
            .gap_1p5()
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(if ready(checks) { theme.text_subtle } else { color(Status::Fail) })
                    .child(format!("SETUP — {}", summary(checks))),
            )
            .children(
                checks
                    .iter()
                    // Passing checks are noise next to a failing one.
                    .filter(|c| c.status != Status::Ok)
                    .map(|c| {
                        div()
                            .flex()
                            .flex_col()
                            .gap_0p5()
                            .px_2()
                            .py_1p5()
                            .rounded(px(4.0))
                            .bg(theme.bg_card)
                            .border_l_2()
                            .border_color(color(c.status))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.text_primary)
                                    .child(c.title.clone()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.text_muted)
                                    .child(c.detail.clone()),
                            )
                            .children((!c.remedy.is_empty()).then(|| {
                                div()
                                    .text_xs()
                                    .text_color(color(c.status))
                                    .child(c.remedy.clone())
                            }))
                    }),
            ),
    )
}

/// One row of label/value chips, as both the host-resource row and the usage
/// row draw them.
fn stat_chip_row(theme: &Theme, pairs: Vec<(&'static str, String)>) -> impl IntoElement {
    div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_2()
        .px_2p5()
        .py_1p5()
        .rounded(px(6.0))
        .bg(theme.bg_card)
        .border_1()
        .border_color(theme.border_subtle)
        .children(pairs.into_iter().map(|(label, value)| {
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_1()
                .child(div().text_xs().text_color(theme.text_subtle).child(label))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.text_primary)
                        .child(value),
                )
        }))
}

/// Local usage, in place of upstream's plan quota: there is no cap to show, so
/// this shows what the hardware actually did. Hidden until the first turn —
/// a row of zeroes teaches the reader nothing.
fn render_usage_section(
    theme: &Theme,
    usage: &crate::state::usage_stats::UsageStats,
) -> Option<impl IntoElement> {
    use crate::state::usage_stats::{human_count, human_dur};

    if usage.is_empty() {
        return None;
    }
    let total = usage.total();
    let chips = stat_chip_row(
        theme,
        vec![
            ("Turns", human_count(total.turns)),
            ("Tokens out", human_count(total.tokens_out)),
            ("Tools", human_count(total.tool_calls)),
            ("Time", human_dur(total.wall_secs)),
            ("tok/s", format!("{:.0}", total.tokens_per_sec())),
        ],
    );

    // Busiest few only: this panel is 400px wide and the tally is unbounded.
    let per_model: Vec<_> = usage
        .by_volume()
        .into_iter()
        .take(3)
        .map(|(name, u)| {
            let label = name.to_string();
            let detail = format!(
                "{} turns · {} tok · {}",
                human_count(u.turns),
                human_count(u.tokens_out),
                human_dur(u.wall_secs)
            );
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_primary)
                        .truncate()
                        .child(label),
                )
                .child(div().text_xs().text_color(theme.text_subtle).child(detail))
        })
        .collect();

    Some(
        div()
            .flex()
            .flex_col()
            .gap_1p5()
            .child(
                div()
                    .text_xs()
                    .text_color(theme.text_subtle)
                    .child("Local usage"),
            )
            .child(chips)
            .children(per_model),
    )
}

pub fn render_inference_health_dashboard(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;
    let health = &state.inference_health;
    // Refreshed by the render tick; drawn from the last sample so the panel
    // never blocks on sysinfo.
    let res = host_resources();
    let resource_row = stat_chip_row(
        theme,
        vec![
            ("IDE", format!("{} MB", res.process_mb)),
            ("CPU", format!("{:.0}%", res.cpu_pct)),
            (
                "RAM",
                if res.ram_total_gb > 0 {
                    format!("{} / {} GB", res.ram_used_gb, res.ram_total_gb)
                } else {
                    "—".to_string()
                },
            ),
            (
                "Disk free",
                res.disk_free_gb
                    .map(|gb| format!("{gb} GB"))
                    .unwrap_or_else(|| "—".to_string()),
            ),
        ],
    );

    let max_height = (state.layout.last_window_h - 52.0).clamp(0.0, 620.0);
    div()
        .id("inference-health-backdrop")
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .px_4()
        .bg(rgba(0x00000066))
        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
            this.state.inference_health.visible = false;
            cx.stop_propagation();
            cx.notify();
        }))
        .child(
            div()
                .id("inference-health-dialog")
                .w_full()
                .max_w(px(470.0))
                .max_h(px(max_height))
                .min_h_0()
                .overflow_hidden()
                .bg(theme.bg_panel)
                .border_1()
                .border_color(theme.border_subtle)
                .rounded(px(8.0))
                .shadow_xl()
                .p_3()
                .flex()
                .flex_col()
                .gap_2()
                .text_color(theme.text_primary)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(render_header(theme, health, cx))
                .child(
                    div()
                        .id("inference-health-details")
                        .flex_auto()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .overflow_y_scroll()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_shrink_0()
                                .gap_3()
                                .child(render_status_metrics(theme, health))
                                .children(render_readiness_section(theme, health))
                                .child(resource_row)
                                .children(render_usage_section(theme, &state.usage))
                                .child(render_models_section(theme, health, cx)),
                        ),
                )
                .child(render_footer_actions(theme, cx)),
        )
}

#[cfg(test)]
mod tests {
    use super::InferenceHealthState;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::time::Duration;

    #[test]
    fn probe_falls_back_to_openai_model_path_after_error_response() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = server.local_addr().unwrap();
        let worker = std::thread::spawn(move || {
            let requests = [
                ("/api/v1/models", "404 Not Found", r#"{"error":"no route"}"#),
                ("/v1/models", "200 OK", r#"{"data":[{"id":"local-model"}]}"#),
            ];
            for (path, status, body) in requests {
                let (mut stream, _) = server.accept().unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                let mut reader = BufReader::new(&stream);
                let mut request_line = String::new();
                reader.read_line(&mut request_line).unwrap();
                assert_eq!(request_line.split_whitespace().nth(1), Some(path));
                loop {
                    let mut header = String::new();
                    if reader.read_line(&mut header).unwrap() == 0 || header == "\r\n" {
                        break;
                    }
                }
                write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len(),
                ).unwrap();
            }
        });

        let (_, models) =
            InferenceHealthState::fetch_models_blocking(&format!("http://{address}")).unwrap();
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].id, "local-model");
        worker.join().unwrap();
    }
}
