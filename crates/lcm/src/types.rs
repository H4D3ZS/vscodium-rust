use serde::{Deserialize, Serialize};

/// A message as stored (verbatim) in the lossless log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredMessage {
    /// Row id; `0` before the message has been appended.
    pub id: i64,
    pub role: String,
    pub content: String,
    pub tool_name: Option<String>,
    pub tool_args: Option<String>,
    pub tool_output: Option<String>,
    /// Estimated token count; `0` on input means "compute on append".
    pub token_est: usize,
    /// Unix seconds; `0` on input means "now" on append.
    pub created_at: i64,
}

impl StoredMessage {
    /// A plain (non-tool) message.
    pub fn new(role: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            id: 0,
            role: role.into(),
            content: content.into(),
            tool_name: None,
            tool_args: None,
            tool_output: None,
            token_est: 0,
            created_at: 0,
        }
    }

    /// Attach a tool call (name, args, output) to this message.
    pub fn with_tool(
        mut self,
        name: impl Into<String>,
        args: Option<String>,
        output: Option<String>,
    ) -> Self {
        self.tool_name = Some(name.into());
        self.tool_args = args;
        self.tool_output = output;
        self
    }

    /// Token estimate over every textual field.
    pub fn estimate(&self) -> usize {
        let opt = |o: &Option<String>| o.as_deref().map_or(0, estimate_tokens);
        estimate_tokens(&self.content)
            + opt(&self.tool_name)
            + opt(&self.tool_args)
            + opt(&self.tool_output)
    }
}

/// A `grep` search hit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hit {
    pub id: i64,
    pub role: String,
    /// Short excerpt with matches wrapped in `[` `]`.
    pub snippet: String,
    pub created_at: i64,
}

/// Store-wide counters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    pub message_count: u64,
    pub total_tokens: u64,
    pub db_bytes: u64,
}

/// Cheap token estimate: ~4 bytes per token, rounded up.
pub fn estimate_tokens(s: &str) -> usize {
    s.len().div_ceil(4)
}
