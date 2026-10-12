use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MessageRole {
    User,
    Assistant,
    System,
    Tool,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct ChatToolCall {
    pub name: String,
    pub args: String,
    pub output: Option<String>,
    pub completed: bool,
    pub duration_ms: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AgentStep {
    pub label: String,
    pub status: String, // "running", "completed", "failed"
    pub duration_ms: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AgentArtifact {
    pub title: String,
    pub path: String,
    pub kind: String, // "diff", "file", "walkthrough", "plan"
    pub diff_content: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AttachedContext {
    pub kind: String, // "codebase", "docs", "web", "file"
    pub id: String,
    pub name: String,
    pub path: Option<String>,
}

/// One conversation. Persisted to `~/.vscodium-rust/chats.json`, so the fields
/// a restart has to survive carry `#[serde(default)]` and an old file still
/// loads.
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct AgentThread {
    pub id: String,
    pub title: String,
    pub created_at: String,
    pub messages: Vec<ChatMessage>,
    /// Unix seconds of the last message, for "most recent first" ordering.
    #[serde(default)]
    pub updated_at: i64,
    /// Pinned threads sort above everything and are never trimmed.
    #[serde(default)]
    pub pinned: bool,
    /// Out of the main list but still on disk.
    #[serde(default)]
    pub archived: bool,
    /// Workspace the conversation belongs to, so the list can be scoped to the
    /// project in front of you.
    #[serde(default)]
    pub workspace: Option<std::path::PathBuf>,
}

impl AgentThread {
    /// A conversation nobody has spoken in yet — not worth persisting.
    pub fn is_empty(&self) -> bool {
        self.messages.is_empty()
    }

    /// Title from the first user message, the way the upstream task list
    /// names tasks. Keeps the generated "New Conversation N" until there is
    /// something better to show.
    pub fn retitle_from_first_message(&mut self) {
        if !(self.title.is_empty() || self.title.starts_with("New Conversation") || self.title.starts_with("Chat ")) {
            return;
        }
        if let Some(first) = self.messages.iter().find(|m| m.is_user) {
            let line = first.text.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
            if line.is_empty() {
                return;
            }
            let mut title: String = line.chars().take(60).collect();
            if line.chars().count() > 60 {
                title.push('…');
            }
            self.title = title;
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct TokenMetrics {
    pub predicted_per_second: Option<f64>,
    pub predicted_tokens: Option<usize>,
    pub predicted_ms: Option<f64>,
    pub prompt_per_second: Option<f64>,
    pub prompt_ms: Option<f64>,
    pub cache_n: Option<usize>,
    pub draft_tokens: Option<usize>,
    pub draft_accepted: Option<usize>,
    pub mtp_acceptance_rate: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: MessageRole,
    pub is_user: bool,
    pub text: String,
    pub thoughts: Option<String>,
    pub thought_duration_ms: Option<u64>,
    pub tool_calls: Vec<ChatToolCall>,
    pub steps: Vec<AgentStep>,
    pub artifacts: Vec<AgentArtifact>,
    pub context: Vec<AttachedContext>,
    pub checkpoint_id: Option<String>,
    pub checkpoint_description: Option<String>,
    pub is_subagent_response: bool,
    pub timestamp: String,
    pub token_metrics: Option<TokenMetrics>,
}

impl ChatMessage {
    pub fn user(text: impl Into<String>) -> Self {
        Self {
            role: MessageRole::User,
            is_user: true,
            text: text.into(),
            thoughts: None,
            thought_duration_ms: None,
            tool_calls: Vec::new(),
            steps: Vec::new(),
            artifacts: Vec::new(),
            context: Vec::new(),
            checkpoint_id: None,
            checkpoint_description: None,
            is_subagent_response: false,
            timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
            token_metrics: None,
        }
    }

    pub fn assistant(text: impl Into<String>) -> Self {
        Self {
            role: MessageRole::Assistant,
            is_user: false,
            text: text.into(),
            thoughts: None,
            thought_duration_ms: None,
            tool_calls: Vec::new(),
            steps: Vec::new(),
            artifacts: Vec::new(),
            context: Vec::new(),
            checkpoint_id: None,
            checkpoint_description: None,
            is_subagent_response: false,
            timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
            token_metrics: None,
        }
    }

    pub fn with_thoughts(mut self, thoughts: impl Into<String>, duration_ms: u64) -> Self {
        self.thoughts = Some(thoughts.into());
        self.thought_duration_ms = Some(duration_ms);
        self
    }

    pub fn with_context(mut self, ctx: AttachedContext) -> Self {
        self.context.push(ctx);
        self
    }

    pub fn with_checkpoint(mut self, cp: impl Into<String>, desc: impl Into<String>) -> Self {
        self.checkpoint_id = Some(cp.into());
        self.checkpoint_description = Some(desc.into());
        self
    }

    pub fn with_artifact(mut self, artifact: AgentArtifact) -> Self {
        self.artifacts.push(artifact);
        self
    }
}

#[derive(Clone, Default)]
pub struct AiTurnState {
    pub is_running: bool,
    pub streamed_content: Arc<Mutex<String>>,
    pub streamed_thoughts: Arc<Mutex<String>>,
    pub tool_calls: Arc<Mutex<Vec<ChatToolCall>>>,
    pub finished_turn: Arc<Mutex<Option<ChatMessage>>>,
    pub live_tokens_count: Arc<Mutex<usize>>,
    pub live_tokens_per_sec: Arc<Mutex<f64>>,
    pub live_elapsed_secs: Arc<Mutex<f64>>,
    pub live_mtp_rate: Arc<Mutex<Option<f64>>>,
    pub final_metrics: Arc<Mutex<Option<TokenMetrics>>>,
}

impl AiTurnState {
    pub fn reset(&mut self) {
        self.is_running = true;
        if let Ok(mut sc) = self.streamed_content.lock() {
            sc.clear();
        }
        if let Ok(mut st) = self.streamed_thoughts.lock() {
            st.clear();
        }
        if let Ok(mut tc) = self.tool_calls.lock() {
            tc.clear();
        }
        if let Ok(mut fin) = self.finished_turn.lock() {
            *fin = None;
        }
        if let Ok(mut ltc) = self.live_tokens_count.lock() {
            *ltc = 0;
        }
        if let Ok(mut tps) = self.live_tokens_per_sec.lock() {
            *tps = 0.0;
        }
        if let Ok(mut el) = self.live_elapsed_secs.lock() {
            *el = 0.0;
        }
        if let Ok(mut mtp) = self.live_mtp_rate.lock() {
            *mtp = None;
        }
        if let Ok(mut fm) = self.final_metrics.lock() {
            *fm = None;
        }
    }
}

/// Label for a thinking block: streaming, finished with a duration, or
/// finished without one.
pub fn format_thought_label(duration_ms: Option<u64>, is_streaming: bool) -> String {
    if is_streaming {
        "Thinking...".to_string()
    } else if let Some(ms) = duration_ms {
        format!("Thought for {:.1}s", ms as f64 / 1000.0)
    } else {
        "Thought process".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_chat_message_user_builder() {
        let msg = ChatMessage::user("Hello agent")
            .with_thoughts("Thinking...", 1500)
            .with_context(AttachedContext {
                kind: "file".to_string(),
                id: "ctx1".to_string(),
                name: "main.rs".to_string(),
                path: Some("src/main.rs".to_string()),
            })
            .with_checkpoint("cp_001", "Initial checkpoint")
            .with_artifact(AgentArtifact {
                title: "Patch".to_string(),
                path: "patch.diff".to_string(),
                kind: "diff".to_string(),
                diff_content: Some("+ new line".to_string()),
            });

        assert_eq!(msg.role, MessageRole::User);
        assert!(msg.is_user);
        assert_eq!(msg.text, "Hello agent");
        assert_eq!(msg.thoughts.as_deref(), Some("Thinking..."));
        assert_eq!(msg.thought_duration_ms, Some(1500));
        assert_eq!(msg.context.len(), 1);
        assert_eq!(msg.context[0].name, "main.rs");
        assert_eq!(msg.checkpoint_id.as_deref(), Some("cp_001"));
        assert_eq!(msg.checkpoint_description.as_deref(), Some("Initial checkpoint"));
        assert_eq!(msg.artifacts.len(), 1);
        assert_eq!(msg.artifacts[0].title, "Patch");
    }

    #[test]
    fn test_chat_message_assistant_builder() {
        let msg = ChatMessage::assistant("I fixed the bug.");
        assert_eq!(msg.role, MessageRole::Assistant);
        assert!(!msg.is_user);
        assert_eq!(msg.text, "I fixed the bug.");
        assert!(msg.tool_calls.is_empty());
        assert!(msg.steps.is_empty());
    }

    #[test]
    fn test_ai_turn_state_reset() {
        let mut turn = AiTurnState::default();

        // Simulate active stream and metrics
        *turn.streamed_content.lock().unwrap_or_else(|e| e.into_inner()) = "partial answer".to_string();
        *turn.streamed_thoughts.lock().unwrap_or_else(|e| e.into_inner()) = "planning step".to_string();
        turn.tool_calls.lock().unwrap_or_else(|e| e.into_inner()).push(ChatToolCall {
            name: "fs_read".to_string(),
            args: "{}".to_string(),
            output: None,
            completed: false,
            duration_ms: None,
        });
        *turn.live_tokens_count.lock().unwrap_or_else(|e| e.into_inner()) = 128;
        *turn.live_tokens_per_sec.lock().unwrap_or_else(|e| e.into_inner()) = 42.5;

        // Reset
        turn.reset();

        assert!(turn.is_running);
        assert!(turn.streamed_content.lock().unwrap_or_else(|e| e.into_inner()).is_empty());
        assert!(turn.streamed_thoughts.lock().unwrap_or_else(|e| e.into_inner()).is_empty());
        assert!(turn.tool_calls.lock().unwrap_or_else(|e| e.into_inner()).is_empty());
        assert_eq!(*turn.live_tokens_count.lock().unwrap_or_else(|e| e.into_inner()), 0);
        assert_eq!(*turn.live_tokens_per_sec.lock().unwrap_or_else(|e| e.into_inner()), 0.0);
    }

    #[test]
    fn test_format_thought_label() {
        assert_eq!(format_thought_label(None, true), "Thinking...");
        assert_eq!(format_thought_label(Some(3000), true), "Thinking...");
        assert_eq!(format_thought_label(Some(2500), false), "Thought for 2.5s");
        assert_eq!(format_thought_label(Some(800), false), "Thought for 0.8s");
        assert_eq!(format_thought_label(None, false), "Thought process");
    }
}

