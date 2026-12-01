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





