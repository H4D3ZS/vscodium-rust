//! Shared mutable state of one `autonomous_loop` run.
use crate::domain::ai::engine::types::*;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Arc;

/// Every value that crosses a phase boundary of the agent loop. Run-level
/// fields are set during setup; the per-turn fields are rewritten each iteration.
#[derive(Default)]
pub struct LoopState {
    pub req: AiRequest,
    pub on_chunk: Option<Arc<dyn Fn(&str) + Send + Sync>>,
    pub request_id: String,
    pub is_local_provider: bool,
    pub is_ultra_small: bool,
    pub task_desc: String,
    pub is_social_turn: bool,
    pub offload_stall_hint: Option<String>,
    pub project_path: String,
    pub project_name: String,
    pub files_list: String,
    pub root: PathBuf,
    pub project_memory: String,
    pub repo_map: String,
    pub aim_indexed_files: usize,
    pub messages: Vec<ChatMessage>,
    pub phase_files_written: Vec<String>,
    pub run_files_written: Vec<String>,
    pub best_response: String,
    pub empty_stall: u32,
    pub yolo_nudges: u32,
    pub phase_wrap_every: u32,
    pub tools: Vec<Value>,
    pub is_small_model: bool,
    pub recent_tool_calls: Vec<String>,
    pub tools_run_this_turn: u32,
    pub no_tool_content_turns: u32,
    pub force_text_tool_protocol: bool,
    pub action_tools_run_this_turn: u32,
    pub unverified_edits: bool,
    pub any_rust_edit: bool,
    pub verify_fix_attempts: u32,
    pub last_user_text: String,
    pub prompt_demands_action: bool,
    pub mode_str: String,
    pub is_offensive_engagement: bool,
    pub security_tools_requested: bool,
    pub is_chat_mode: bool,
    pub is_persistent_mode: bool,
    pub max_iterations: usize,
    pub refusal_reframes: u32,
    pub active_provider: String,
    pub active_model: String,
    pub was_advisor_iteration: bool,
    pub advisor_plan_phase: bool,
    pub openai_compat: bool,
    pub turn_tools: Vec<Value>,
    pub payload: Value,
    pub endpoint: String,
    pub request_url: String,
    pub timeout_secs: u64,
    pub provider_key: String,
    pub active_provider_lc: String,
    pub full_content: String,
    pub reasoning_buf: String,
    pub native_tool_calls: Vec<ToolCall>,
    pub stream_stalled: bool,
    pub chat_message: ChatMessage,
    pub final_text: String,
    pub yolo_guard: Option<YoloGuard>,
    /// Untrusted content (web, outside file, MCP, skill) entered this run and
    /// no Dangerous action has been confirmed since.
    pub tainted: bool,
    pub budget: super::budget::RunBudget,
    pub mcp_tools: Vec<Value>,
    pub supports_native_tools_payload: bool,
    pub system_msg: String,
    pub system_blocks: Vec<Value>,
    pub is_knowledge_only: bool,
    pub local_system: String,
    pub final_messages: Vec<ChatMessage>,
    pub use_top_level_system: bool,
    pub is_native_api: bool,
    pub response: Option<reqwest::Response>,
    pub stream: StreamStats,
    pub prefetched: std::collections::HashMap<usize, Result<Value, String>>,
    /// `allowed-tools` of the skill(s) activated this turn; None = no limit.
    pub skill_allowed: Option<Vec<String>>,
    pub raw_completion_keyword: bool,
    pub verify_blocked_completion: bool,
}

impl LoopState {
    pub fn new(req: AiRequest, on_chunk: Option<Arc<dyn Fn(&str) + Send + Sync>>) -> Self {
        Self {
            req,
            on_chunk,
            ..Default::default()
        }
    }

    /// Keeps the system prompt plus the last 15 messages once the history passes
    /// 20, so it cannot grow unbounded between phase wraps. True if it trimmed.
    pub fn cap_messages(&mut self) -> bool {
        if self.messages.len() <= 20 {
            return false;
        }
        let sys = self.messages.iter().find(|m| m.role == "system").cloned();
        let keep_from = self.messages.len().saturating_sub(15);
        let kept: Vec<ChatMessage> = self.messages.drain(keep_from..).collect();
        self.messages.clear();
        self.messages.extend(sys);
        self.messages.extend(kept);
        true
    }
}

/// State of one tool call while it is parsed, executed and recorded.
pub struct ToolRun {
    pub tool_call: ToolCall,
    pub tool_idx: usize,
    pub tool_name: String,
    pub tool_args_json: Value,
    pub tool_result: Result<Value, String>,
    pub pre_check_warning: Option<String>,
    pub proposal_path: Option<String>,
    pub proposal_old: Option<String>,
    pub is_blocked: bool,
    pub blocked_msg: String,
}

impl ToolRun {
    pub fn new(tool_call: ToolCall, tool_idx: usize) -> Self {
        Self {
            tool_call,
            tool_idx,
            tool_name: String::new(),
            tool_args_json: Value::Null,
            tool_result: Ok(Value::Null),
            pre_check_warning: None,
            proposal_path: None,
            proposal_old: None,
            is_blocked: false,
            blocked_msg: String::new(),
        }
    }
}

/// Bookkeeping of the SSE stream being read for the current turn.
pub struct StreamStats {
    pub sse_lines_seen: usize,
    pub anthropic_tool_builders: std::collections::HashMap<usize, (String, String, String)>,
    pub tokens_count: usize,
    pub start_time: std::time::Instant,
    pub last_progress_emit: std::time::Instant,
    pub emit_progress: bool,
    pub line_buffer: String,
    pub token_deadline: std::time::Instant,
    pub max_activity: usize,
    pub last_loop_scan_len: usize,
}

impl Default for StreamStats {
    fn default() -> Self {
        let now = std::time::Instant::now();
        Self {
            sse_lines_seen: 0,
            anthropic_tool_builders: Default::default(),
            tokens_count: 0,
            start_time: now,
            last_progress_emit: now,
            emit_progress: false,
            line_buffer: String::new(),
            token_deadline: now,
            max_activity: 0,
            last_loop_scan_len: 0,
        }
    }
}

/// Turns YOLO back off when the run that auto-enabled it ends, on any exit path
/// (success, error, early `Done`, panic or a dropped future).
pub struct YoloGuard(pub std::sync::Arc<std::sync::atomic::AtomicBool>);

impl Drop for YoloGuard {
    fn drop(&mut self) {
        self.0.store(false, std::sync::atomic::Ordering::SeqCst);
    }
}
