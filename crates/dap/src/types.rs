//! Typed views of the DAP messages the IDE consumes.

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceBreakpoint {
    pub line: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub condition: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hit_condition: Option<String>,
    /// Makes this a logpoint: the adapter logs the message instead of stopping.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub log_message: Option<String>,
}

impl SourceBreakpoint {
    pub fn at(line: u32) -> Self {
        Self { line, ..Self::default() }
    }
}

/// Result entry of `setBreakpoints`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct BreakpointInfo {
    #[serde(default)]
    pub verified: bool,
    #[serde(default)]
    pub line: Option<u32>,
    #[serde(default)]
    pub message: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Thread {
    pub id: i64,
    #[serde(default)]
    pub name: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Source {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub path: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct StackFrame {
    pub id: i64,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub source: Option<Source>,
    #[serde(default)]
    pub line: u32,
    #[serde(default)]
    pub column: u32,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Scope {
    pub name: String,
    pub variables_reference: i64,
    #[serde(default)]
    pub expensive: bool,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Variable {
    pub name: String,
    #[serde(default)]
    pub value: String,
    #[serde(default, rename = "type")]
    pub type_name: Option<String>,
    /// Non-zero when the value has children to fetch lazily.
    #[serde(default)]
    pub variables_reference: i64,
    #[serde(default)]
    pub evaluate_name: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EvalResult {
    pub result: String,
    #[serde(default, rename = "type")]
    pub type_name: Option<String>,
    #[serde(default)]
    pub variables_reference: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EvalContext {
    Watch,
    Repl,
    Hover,
}

impl EvalContext {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Watch => "watch",
            Self::Repl => "repl",
            Self::Hover => "hover",
        }
    }
}

/// Events pushed by the adapter, normalised.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Initialized,
    Stopped { reason: String, thread_id: Option<i64>, all_threads: bool, text: Option<String> },
    Continued { thread_id: i64, all_threads: bool },
    Output { category: String, text: String },
    Exited { code: i64 },
    Terminated,
    Thread { reason: String, thread_id: i64 },
    /// Any event this client does not model.
    Other { name: String, body: Value },
    /// The transport closed (adapter crashed or exited).
    Closed,
}

impl Event {
    pub fn parse(name: &str, body: &Value) -> Self {
        let s = |k: &str| body.get(k).and_then(Value::as_str).map(str::to_string);
        let i = |k: &str| body.get(k).and_then(Value::as_i64);
        let b = |k: &str| body.get(k).and_then(Value::as_bool).unwrap_or(false);
        match name {
            "initialized" => Self::Initialized,
            "stopped" => Self::Stopped {
                reason: s("reason").unwrap_or_default(),
                thread_id: i("threadId"),
                all_threads: b("allThreadsStopped"),
                text: s("text").or_else(|| s("description")),
            },
            "continued" => Self::Continued { thread_id: i("threadId").unwrap_or(0), all_threads: b("allThreadsContinued") },
            "output" => Self::Output {
                category: s("category").unwrap_or_else(|| "console".into()),
                text: s("output").unwrap_or_default(),
            },
            "exited" => Self::Exited { code: i("exitCode").unwrap_or(0) },
            "terminated" => Self::Terminated,
            "thread" => Self::Thread { reason: s("reason").unwrap_or_default(), thread_id: i("threadId").unwrap_or(0) },
            other => Self::Other { name: other.to_string(), body: body.clone() },
        }
    }
}
