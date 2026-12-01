use super::{sub, Flow, LoopState, PromptParts, ToolRun};
use crate::domain::ai::engine::autonomous::*;
use crate::domain::ai::engine::sentient::{Sentient, LOCAL_ESSENTIAL_TOOLS};
use crate::domain::ai::engine::streaming::push_chat_stream;
use crate::domain::ai::engine::types::*;
use crate::domain::safe_io::drain_front_to_cap;
use anyhow::{anyhow, Result};
use futures::StreamExt;
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use std::sync::Arc;

impl Sentient {

    pub(crate) async fn connectivity_preflight(&self, st: &mut LoopState) -> Result<()> {
        // Connectivity preflight: a down local server or an unloaded model is the
        // other silent-stall cause. Fail fast with a clear error when unreachable;
        // warn (reusing the offload-warning channel) when the model isn't listed.
        if st.is_local_provider {
            match self
                .local_connectivity_preflight(&st.req.provider, &st.req.model)
                .await
            {
                Ok(Some(warn)) => {
                    println!("[{}] CONNECTIVITY PREFLIGHT: {}", st.request_id, warn);
                    self.emit_event("ai-offload-warning", json!({
                        "provider": st.req.provider,
                        "model": st.req.model,
                        "risk": "ModelNotLoaded",
                        "message": warn,
                    }));
                }
                Ok(None) => {}
                Err(e) => {
                    println!("[{}] CONNECTIVITY PREFLIGHT FAILED: {}", st.request_id, e);
                    return Err(e);
                }
            }
        }

        Ok(())
    }

    pub(crate) async fn offload_preflight(&self, st: &mut LoopState) {
        // Offload preflight: predict CPU-spill BEFORE the run. A dense model that
        // spills to CPU on a small GPU can sit in silent prefill for minutes (the
        // gemma-12B-on-8GB stall). Warn the user up front and remember the hint so
        // a later stall can be attributed to offload rather than a dead server.
        st.offload_stall_hint = if st.is_local_provider {
            let pf = crate::gpu_offload::offload_preflight(&st.req.provider, &st.req.model);
            if pf.is_warning() {
                println!("[{}] OFFLOAD PREFLIGHT ({:?}): {}", st.request_id, pf.risk, pf.message);
                self.emit_event("ai-offload-warning", json!({
                    "provider": st.req.provider,
                    "model": st.req.model,
                    "risk": format!("{:?}", pf.risk),
                    "message": pf.message,
                    "recommended_n_gpu_layers": pf.recommended_ngl,
                    "detected_vram_gb": pf.detected_vram_gb,
                    "param_billions": pf.param_billions,
                }));
                Some(pf.message)
            } else {
                None
            }
        } else {
            None
        };

    }

    pub(crate) async fn classify_request(&self, st: &mut LoopState) {
        // Detect "local quantized model" providers early — used throughout the
        // function for budget decisions. The native /api backends (the antigravity local proxy,
        // AND the local DeepSeek-ANE server (llama.cpp / MLX on Apple Silicon)
        // all share the same constraints: limited context, smaller model so
        // the tool catalog must be trimmed, prompts kept lean.
        let p = st.req.provider.to_lowercase();
        st.is_local_provider = p == "antigravity"
            || p == "kortex"
            || p == "deepseek-ane"
            || p == "deepseek_ane"
            || p == "ds2-ane"
            || p == "lemonade"
            || p == "huggingface"
            || st.req.model.to_lowercase().contains("tartarus")
            || st.req.model.to_lowercase().contains("bonsai")
            || st.req.model.to_lowercase().ends_with(".gguf");

        st.is_ultra_small = st.req.model.to_lowercase().contains("tartarus")
            || st.req.model.to_lowercase().contains("0.5b")
            || st.req.model.to_lowercase().contains("1.5b")
            || st.req.model.to_lowercase().contains("tiny");

        st.task_desc = st.req.messages.iter().rev()
            .find(|m| m.role == "user")
            .and_then(|m| m.content.as_ref())
            .map(|c| c.as_str().to_lowercase())
            .unwrap_or_default();

        st.is_social_turn = {
            let t = st.task_desc.trim();
            t == "hello" || t == "hi" || t == "hey" || t == "yo" || t == "greetings"
                || t.starts_with("hello ") || t.starts_with("hi ") || t.starts_with("hey ")
                || t == "who are you" || t == "what are you" || t == "help" || t == "thanks" || t == "thank you"
                || t.contains("introduce yourself") || t.contains("who are you") || t.contains("what are you")
                || t.contains("what can you do") || t.contains("tell me about yourself")
                || t == "ping" || t == "test" || t.contains("are you alive") || t.contains("are you working")
        };

    }
}
