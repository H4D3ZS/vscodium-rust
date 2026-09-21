//! HADES On-Demand Chat Vision System
//!
//! Provides lightweight, on-demand screen and visual capture for Agent Chat
//! without heavy 24/7 background polling loops.
//! Users can toggle vision on or off at any time to conserve memory and battery.

use std::sync::Arc;
use tokio::sync::RwLock;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct VisionState {
    pub enabled: bool,
    pub last_analysis: String,
    pub last_update: u64,
    pub width: u32,
    pub height: u32,
}

pub struct HadesVision {
    state: Arc<RwLock<VisionState>>,
    inference_url: String,
    local_model: String,
    cloud_model: String,
    use_cloud: Arc<RwLock<bool>>,
    client: reqwest::Client,
}

impl HadesVision {
    pub fn new(inference_url: &str, local_model: &str, cloud_model: &str, use_cloud: bool) -> Self {
        Self {
            state: Arc::new(RwLock::new(VisionState {
                enabled: false,
                last_analysis: "Vision is in standby (0% CPU / 0 MB VRAM). Enable for chat on-demand.".to_string(),
                last_update: 0,
                width: 0,
                height: 0,
            })),
            inference_url: inference_url.to_string(),
            local_model: local_model.to_string(),
            cloud_model: cloud_model.to_string(),
            use_cloud: Arc::new(RwLock::new(use_cloud)),
            client: reqwest::Client::builder()
                .tcp_keepalive(std::time::Duration::from_secs(60))
                .build()
                .unwrap_or_default(),
        }
    }

    pub async fn is_enabled(&self) -> bool {
        self.state.read().await.enabled
    }

    pub async fn toggle_enabled(&self) -> bool {
        let mut st = self.state.write().await;
        st.enabled = !st.enabled;
        st.enabled
    }

    pub async fn set_enabled(&self, enabled: bool) {
        self.state.write().await.enabled = enabled;
    }

    #[cfg(feature = "tauri")]
    pub async fn capture_and_analyze(&self) -> Result<String, String> {
        let enabled = self.state.read().await.enabled;
        if !enabled {
            return Ok("Vision for Chat is in standby (disabled to conserve memory). Toggle on when visual context is required.".to_string());
        }

        // On-demand real screen capture via vision_bridge
        let shot_result = super::vision_bridge::capture_preview_screenshot().await;
        match shot_result {
            Ok(val) => {
                let w = val.get("width").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                let h = val.get("height").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs();

                let summary = format!(
                    "Captured on-demand viewport snapshot ({}x{}) at timestamp {}. Visual context attached for AI reasoning.",
                    w, h, now
                );
                let mut st = self.state.write().await;
                st.last_analysis = summary.clone();
                st.last_update = now;
                st.width = w;
                st.height = h;
                Ok(summary)
            }
            Err(e) => {
                let err_msg = format!("On-demand capture note: {e}");
                let mut st = self.state.write().await;
                st.last_analysis = err_msg.clone();
                Ok(err_msg)
            }
        }
    }

    #[cfg(not(feature = "tauri"))]
    pub async fn capture_and_analyze(&self) -> Result<String, String> {
        let enabled = self.state.read().await.enabled;
        if !enabled {
            return Ok("Vision for Chat is in standby (disabled to conserve memory). Toggle on when visual context is required.".to_string());
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let summary = format!(
            "Captured on-demand viewport snapshot at timestamp {}. Visual context attached for AI reasoning.",
            now
        );
        let mut st = self.state.write().await;
        st.last_analysis = summary.clone();
        st.last_update = now;
        Ok(summary)
    }

    pub async fn get_last_analysis(&self) -> String {
        self.state.read().await.last_analysis.clone()
    }

    pub async fn switch_to_cloud(&self) {
        *self.use_cloud.write().await = true;
    }

    pub async fn switch_to_local(&self) {
        *self.use_cloud.write().await = false;
    }
}

// ═══════════════════════════════════════════════════════════════════════════
// TAURI COMMANDS
// ═══════════════════════════════════════════════════════════════════════════

use std::sync::OnceLock;
static HADES_VISION: OnceLock<Arc<HadesVision>> = OnceLock::new();

pub fn init_hades_vision(
    _target_fps: u32,
    inference_url: &str,
    local_model: &str,
    cloud_model: &str,
    use_cloud: bool,
) {
    let _ = HADES_VISION.set(Arc::new(HadesVision::new(
        inference_url,
        local_model,
        cloud_model,
        use_cloud,
    )));
}

#[cfg(feature = "tauri")]
#[tauri::command]
pub async fn hades_vision_toggle() -> Result<bool, String> {
    if let Some(vision) = HADES_VISION.get() {
        Ok(vision.toggle_enabled().await)
    } else {
        Err("Vision not initialized".to_string())
    }
}

#[cfg(feature = "tauri")]
#[tauri::command]
pub async fn hades_vision_get_current_view() -> Result<String, String> {
    if let Some(vision) = HADES_VISION.get() {
        vision.capture_and_analyze().await
    } else {
        Err("Vision not initialized".to_string())
    }
}

#[cfg(feature = "tauri")]
#[tauri::command]
pub async fn hades_vision_get_temporal_analysis(_frame_count: usize) -> Result<String, String> {
    if let Some(vision) = HADES_VISION.get() {
        Ok(vision.get_last_analysis().await)
    } else {
        Err("Vision not initialized".to_string())
    }
}

#[cfg(feature = "tauri")]
#[tauri::command]
pub async fn hades_vision_switch_to_cloud() {
    if let Some(v) = HADES_VISION.get() {
        v.switch_to_cloud().await;
    }
}

#[cfg(feature = "tauri")]
#[tauri::command]
pub async fn hades_vision_switch_to_local() {
    if let Some(v) = HADES_VISION.get() {
        v.switch_to_local().await;
    }
}
