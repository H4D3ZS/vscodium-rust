//! ACP agent routing for the agent chat panel.
//!
//! "Built-in (local)" leaves the engine path untouched. Picking an ACP agent
//! makes `send_ai_prompt` hand the turn to `HadesNativeState::send_acp_prompt`,
//! which streams the agent's events into the same `ai_turn` buffers the engine
//! path uses, so text, thoughts and tool calls render with the existing bubbles.
//! Plans, diffs and permission prompts live in [`AcpLive`] and are drawn by
//! `acp_chat_view`.

use crate::app_state::{ChatMessage, ChatToolCall, HadesNativeState};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc::unbounded_channel;
use ::engine::domain::acp::backend::run_turn;
use ::engine::domain::acp::registry::{all_agents, config_path, presets};
use ::engine::domain::acp::{
    profiles, AcpBackend, AcpEvent, AgentBackend, AgentSpec, PermissionPrompt, PlanItem,
    ProfileStore, StopKind,
};

type TurnHandle = Arc<Mutex<crate::app_state::AiTurnState>>;

/// A file change an agent reported (old text is `None` for new files).
#[derive(Clone)]
pub struct DiffView {
    pub path: PathBuf,
    pub old: Option<String>,
    pub new: String,
}

/// Non-text turn state the panel draws on top of the chat.
#[derive(Default)]
pub struct AcpLive {
    pub plan: Vec<PlanItem>,
    pub permissions: Vec<PermissionPrompt>,
    pub diffs: Vec<DiffView>,
}

#[derive(Clone, Default)]
pub struct AcpChatState {
    /// `None` means "Built-in (local)".
    pub selected: Option<AgentSpec>,
    pub picker_open: bool,
    /// Presets plus user agents, refreshed whenever the picker opens.
    pub agents: Vec<AgentSpec>,
    /// Claude account profiles, reloaded from disk whenever a session spawns.
    pub profiles: Arc<Mutex<ProfileStore>>,
    pub live: Arc<Mutex<AcpLive>>,
    session: Arc<Mutex<Option<Arc<AcpBackend>>>>,
    runtime: Arc<Mutex<Option<Arc<tokio::runtime::Runtime>>>>,
}

impl AcpChatState {
    pub fn is_active(&self) -> bool {
        self.selected.is_some()
    }

    pub fn toggle_picker(&mut self) {
        self.picker_open = !self.picker_open;
        if self.picker_open {
            self.agents = all_agents(&config_path()).unwrap_or_else(|_| presets());
        }
    }

    /// Switches agent. Dropping the old session ends its process.
    pub fn select(&mut self, spec: Option<AgentSpec>) {
        self.selected = spec;
        self.picker_open = false;
        if let Ok(mut s) = self.session.lock() {
            *s = None;
        }
        if let Ok(mut live) = self.live.lock() {
            *live = AcpLive::default();
        }
    }

    pub fn resolve_permission(&self, id: u64, option: Option<String>) {
        if let Some(b) = self.session.lock().ok().and_then(|s| s.clone()) {
            b.resolve_permission(id, option);
        }
        if let Ok(mut live) = self.live.lock() {
            live.permissions.retain(|p| p.id != id);
        }
    }

    pub fn cancel(&self) {
        let Some(b) = self.session.lock().ok().and_then(|s| s.clone()) else { return };
        self.runtime().spawn(async move { b.cancel().await });
        if let Ok(mut live) = self.live.lock() {
            live.permissions.clear();
        }
    }

    fn runtime(&self) -> Arc<tokio::runtime::Runtime> {
        let mut slot = self.runtime.lock().unwrap_or_else(|e| e.into_inner());
        slot.get_or_insert_with(|| {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .expect("ACP runtime");
            Arc::new(rt)
        })
        .clone()
    }

    async fn ensure_session(&self, spec: &AgentSpec, root: PathBuf) -> Result<Arc<AcpBackend>, String> {
        if let Some(existing) = self.session.lock().ok().and_then(|s| s.clone()) {
            return Ok(existing);
        }
        let spec = self.with_active_profile(spec);
        let backend = Arc::new(AcpBackend::spawn(&spec, root).await.map_err(|e| e.to_string())?);
        if let Ok(mut s) = self.session.lock() {
            *s = Some(backend.clone());
        }
        Ok(backend)
    }

    /// For the Claude Code agent, merges the active account profile's
    /// environment into a copy of `spec`; any other agent passes through
    /// unchanged. Reloads the store from disk so a profile edited on disk takes
    /// effect on the next session, and persists any fail-over rotation.
    fn with_active_profile(&self, spec: &AgentSpec) -> AgentSpec {
        let mut spec = spec.clone();
        if spec.id != profiles::CLAUDE_CODE_ID {
            return spec;
        }
        let path = profiles::store_path();
        let mut store = ProfileStore::load(&path).unwrap_or_default();
        store.apply(&mut spec, |v| std::env::var(v).ok(), std::time::SystemTime::now());
        let _ = store.save(&path);
        if let Ok(mut p) = self.profiles.lock() {
            *p = store;
        }
        spec
    }

    /// Counts one turn against the active profile and persists it.
    fn note_profile_turn(&self) {
        if let Ok(mut store) = self.profiles.lock() {
            store.note_turn();
            let _ = store.save(&profiles::store_path());
        }
    }

    /// On a usage-limit error, marks the active profile limited and drops the
    /// session so the next turn can fail over (when `auto_switch_on_limit`).
    fn note_profile_limit(&self, note: &str) {
        if !profiles::is_usage_limit(note) {
            return;
        }
        if let Ok(mut store) = self.profiles.lock() {
            store.note_limit(std::time::SystemTime::now(), profiles::DEFAULT_COOLDOWN);
            let _ = store.save(&profiles::store_path());
        }
        if let Ok(mut s) = self.session.lock() {
            *s = None;
        }
    }
}

impl HadesNativeState {
    /// Starts a turn against the selected ACP agent.
    pub fn send_acp_prompt(&mut self, prompt: &str) -> bool {
        let text = prompt.trim().to_string();
        let Some(spec) = self.acp.selected.clone().filter(|_| !text.is_empty() && !self.chat.thinking) else {
            return false;
        };
        self.chat.messages.push(ChatMessage::user(text.clone()));
        self.sync_active_thread();
        self.chat.composer.clear();
        self.chat.thinking = true;
        self.chat.thinking_start = Some(std::time::Instant::now());
        if let Ok(mut t) = self.chat.turn.lock() {
            t.reset();
        }
        if let Ok(mut live) = self.acp.live.lock() {
            *live = AcpLive::default();
        }
        let (acp, turn, root) = (self.acp.clone(), self.chat.turn.clone(), self.workspace.root.clone());
        self.acp.runtime().spawn(drive_turn(acp, spec, root, text, turn));
        true
    }
}

async fn drive_turn(acp: AcpChatState, spec: AgentSpec, root: PathBuf, text: String, turn: TurnHandle) {
    let backend = match acp.ensure_session(&spec, root).await {
        Ok(b) => b,
        Err(e) => return finish(&turn, ChatMessage::assistant(format!("[{}] {e}", spec.name))),
    };
    let is_claude = spec.id == profiles::CLAUDE_CODE_ID;
    if is_claude {
        acp.note_profile_turn();
    }
    let (tx, mut rx) = unbounded_channel();
    tokio::spawn(async move { run_turn(&*backend, text, tx).await });
    let mut sink = TurnSink::new(&turn, &acp.live);
    while let Some(ev) = rx.recv().await {
        if let Some(end) = sink.apply(ev) {
            if let Some(note) = end.as_deref().filter(|_| is_claude) {
                acp.note_profile_limit(note);
            }
            return finish(&turn, sink.final_message(end));
        }
    }
    finish(&turn, sink.final_message(None));
}

fn finish(turn: &TurnHandle, msg: ChatMessage) {
    if let Ok(mut t) = turn.lock() {
        t.is_running = false;
        if let Ok(mut fin) = t.finished_turn.lock() {
            *fin = Some(msg);
        }
    }
}

/// Folds ACP events into the shared turn buffers.
struct TurnSink {
    content: Arc<Mutex<String>>,
    thoughts: Arc<Mutex<String>>,
    tools: Arc<Mutex<Vec<ChatToolCall>>>,
    tool_index: HashMap<String, usize>,
    live: Arc<Mutex<AcpLive>>,
}

impl TurnSink {
    fn new(turn: &TurnHandle, live: &Arc<Mutex<AcpLive>>) -> Self {
        let t = turn.lock().expect("turn state");
        Self {
            content: t.streamed_content.clone(),
            thoughts: t.streamed_thoughts.clone(),
            tools: t.tool_calls.clone(),
            tool_index: HashMap::new(),
            live: live.clone(),
        }
    }

    /// Returns `Some(note)` when the turn ended (note is an error/cancel line).
    fn apply(&mut self, ev: AcpEvent) -> Option<Option<String>> {
        match ev {
            AcpEvent::Text(t) => push(&self.content, &t),
            AcpEvent::Thought(t) => push(&self.thoughts, &t),
            AcpEvent::Notice(n) => push(&self.content, &format!("\n_{n}_\n")),
            AcpEvent::Tool(info) => self.upsert_tool(info),
            AcpEvent::Plan(items) => self.with_live(|l| l.plan = items),
            AcpEvent::Diff { path, old, new } => {
                self.with_live(|l| l.diffs.push(DiffView { path, old, new }))
            }
            AcpEvent::Permission(p) => self.with_live(|l| l.permissions.push(p)),
            AcpEvent::Done(StopKind::Cancelled) => return Some(Some("Cancelled.".into())),
            AcpEvent::Done(StopKind::Refused) => return Some(Some("The agent refused this request.".into())),
            AcpEvent::Done(_) => return Some(None),
            AcpEvent::Error(e) => return Some(Some(format!("Agent error: {e}"))),
        }
        None
    }

    fn with_live(&self, f: impl FnOnce(&mut AcpLive)) {
        if let Ok(mut l) = self.live.lock() {
            f(&mut l);
        }
    }

    fn upsert_tool(&mut self, info: ::engine::domain::acp::ToolInfo) {
        let Ok(mut tools) = self.tools.lock() else { return };
        let done = matches!(info.status.as_str(), "completed" | "failed");
        match self.tool_index.get(&info.id).copied() {
            Some(i) => {
                tools[i].completed = done;
                if info.output.is_some() {
                    tools[i].output = info.output;
                }
            }
            None => {
                self.tool_index.insert(info.id, tools.len());
                tools.push(ChatToolCall {
                    name: info.title,
                    args: String::new(),
                    output: info.output,
                    completed: done,
                    duration_ms: None,
                });
            }
        }
    }

    fn final_message(&self, note: Option<String>) -> ChatMessage {
        let mut text = self.content.lock().map(|c| c.clone()).unwrap_or_default();
        if let Some(n) = note {
            if !text.is_empty() {
                text.push_str("\n\n");
            }
            text.push_str(&format!("[{n}]"));
        }
        let mut msg = ChatMessage::assistant(text);
        let thoughts = self.thoughts.lock().map(|t| t.clone()).unwrap_or_default();
        msg.thoughts = (!thoughts.trim().is_empty()).then_some(thoughts);
        msg.tool_calls = self.tools.lock().map(|t| t.clone()).unwrap_or_default();
        msg
    }
}

fn push(buf: &Arc<Mutex<String>>, s: &str) {
    if let Ok(mut b) = buf.lock() {
        b.push_str(s);
    }
}
