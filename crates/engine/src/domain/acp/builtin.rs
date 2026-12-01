//! Built-in backend: drives the engine's `Sentient::autonomous_loop` headlessly
//! (same agent, tools, memory and MCP registry as the IDE's agent panel).
//!
//! Configuration via environment: `VSCODIUM_ACP_MODEL`, `VSCODIUM_ACP_PROVIDER`
//! and `VSCODIUM_ACP_URL` (default: Lemonade at `$LEMONADE_URL` or
//! `http://127.0.0.1:13305`); `VSCODIUM_ACP_YOLO=1` skips dangerous-tool prompts.

use super::backend::{AgentBackend, EventSink};
use super::chunks::ChunkParser;
use super::events::{AcpEvent, PermissionOption, PermissionPrompt, StopKind};
use crate::domain::ai::engine::types::{AiRequest, ChatMessage, MessageContent};
use crate::event_sink::EventSink as EngineEvents;
use crate::services::AppServices;
use async_trait::async_trait;
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Routes the engine's `tool_permission_request` events into the active turn.
#[derive(Default)]
struct PermissionBridge {
    sink: Mutex<Option<EventSink>>,
    /// ACP-facing numeric id -> engine tool id.
    ids: Mutex<HashMap<u64, String>>,
    next: AtomicU64,
}

impl EngineEvents for PermissionBridge {
    fn emit(&self, event: &str, payload: Value) {
        if event != "tool_permission_request" {
            return;
        }
        let (Some(tool_id), Some(sink)) =
            (payload["id"].as_str(), self.sink.lock().ok().and_then(|s| s.clone()))
        else {
            return;
        };
        let id = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        if let Ok(mut ids) = self.ids.lock() {
            ids.insert(id, tool_id.to_string());
        }
        let title = format!("Allow {} {}", payload["tool"].as_str().unwrap_or("tool"), payload["args"]);
        let opt = |id: &str, name: &str, allow| PermissionOption { id: id.into(), name: name.into(), allow };
        let options = vec![opt("allow", "Allow", true), opt("deny", "Deny", false)];
        let _ = sink.send(AcpEvent::Permission(PermissionPrompt { id, title, options }));
    }
}

pub struct BuiltinBackend {
    services: AppServices,
    history: tokio::sync::Mutex<Vec<ChatMessage>>,
    bridge: Arc<PermissionBridge>,
    cancelled: std::sync::atomic::AtomicBool,
}

impl BuiltinBackend {
    pub fn new(config_dir: PathBuf) -> Self {
        let services = AppServices::init(config_dir);
        let bridge = Arc::new(PermissionBridge::default());
        if let Ok(mut slot) = services.event_sink.write() {
            *slot = Some(bridge.clone());
        }
        if std::env::var("VSCODIUM_ACP_YOLO").is_ok_and(|v| v == "1") {
            services.ai.engine.yolo_mode.store(true, Ordering::Relaxed);
        }
        Self { services, history: Default::default(), bridge, cancelled: Default::default() }
    }

    fn request(messages: Vec<ChatMessage>) -> AiRequest {
        let env = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
        let url = env("VSCODIUM_ACP_URL")
            .or_else(|| env("LEMONADE_URL"))
            .unwrap_or_else(|| "http://127.0.0.1:13305".into());
        AiRequest {
            provider: env("VSCODIUM_ACP_PROVIDER").unwrap_or_else(|| "lemonade".into()),
            model: env("VSCODIUM_ACP_MODEL").unwrap_or_default(),
            messages,
            temperature: Some(0.2),
            autonomous: true,
            mode: Some("Agent".into()),
            cyber_mode: None,
            root_access: None,
            inference_url: Some(url),
            tools: None,
            reasoning_budget: Some(4096),
            reasoning_effort: Some("medium".into()),
            reasoning_enabled: Some(true),
            feature: Some("Chat".into()),
        }
    }
}

fn message(role: &str, text: String) -> ChatMessage {
    ChatMessage {
        role: role.into(),
        content: Some(MessageContent::Text(text)),
        tool_calls: None,
        tool_call_id: None,
        metadata: None,
    }
}

#[async_trait]
impl AgentBackend for BuiltinBackend {
    fn name(&self) -> String {
        "Built-in (local)".into()
    }

    async fn prompt(&self, text: String, sink: EventSink) -> Result<StopKind, String> {
        let engine = self.services.ai.engine.clone();
        engine.reset_stop_signal();
        self.cancelled.store(false, Ordering::Relaxed);
        if let Ok(mut s) = self.bridge.sink.lock() {
            *s = Some(sink.clone());
        }
        let mut history = self.history.lock().await;
        history.push(message("user", text));

        let parser = Mutex::new(ChunkParser::default());
        let streamed = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (tx, flag) = (sink.clone(), streamed.clone());
        let on_chunk: Arc<dyn Fn(&str) + Send + Sync> = Arc::new(move |chunk: &str| {
            let events = parser.lock().map(|mut p| p.feed(chunk)).unwrap_or_default();
            for ev in events {
                if matches!(ev, AcpEvent::Text(_)) {
                    flag.store(true, Ordering::Relaxed);
                }
                let _ = tx.send(ev);
            }
        });

        let result = engine.clone().autonomous_loop(Self::request(history.clone()), Some(on_chunk)).await;
        if let Ok(mut s) = self.bridge.sink.lock() {
            *s = None;
        }
        match result {
            Ok(answer) => {
                if !streamed.load(Ordering::Relaxed) && !answer.trim().is_empty() {
                    let _ = sink.send(AcpEvent::Text(answer.clone()));
                }
                history.push(message("assistant", answer));
                Ok(StopKind::EndTurn)
            }
            Err(_) if self.cancelled.load(Ordering::Relaxed) => Ok(StopKind::Cancelled),
            Err(e) => Err(e.to_string()),
        }
    }

    async fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
        self.services.ai.engine.stop();
    }

    async fn set_workspace(&self, root: PathBuf) {
        self.services.ai.engine.set_root_path(root);
    }

    fn resolve_permission(&self, id: u64, option: Option<String>) {
        let tool_id = self.bridge.ids.lock().ok().and_then(|mut m| m.remove(&id));
        let engine = &self.services.ai.engine;
        let sender = tool_id.and_then(|t| engine.permission_senders.lock().ok()?.remove(&t));
        if let Some(tx) = sender {
            let _ = tx.send(option.as_deref() == Some("allow"));
        }
    }
}
