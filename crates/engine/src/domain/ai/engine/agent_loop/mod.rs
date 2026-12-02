//! Phase modules of the autonomous agent loop (see docs/agent-loop.md).
mod aim;
pub(crate) mod budget;
mod call;
mod context;
mod control;
mod observe;
mod openai;
mod parse_stream;
mod payload;
mod phases;
mod prompt;
mod prompt_parts;
mod route;
mod setup;
mod source_review;
pub(crate) mod slash;
mod state;
mod stream;
pub(crate) mod taint;
mod tool_exec;
mod tools;
mod turn;

pub use prompt_parts::PromptParts;
pub use state::{LoopState, StreamStats, ToolRun, YoloGuard};

/// Cold-start (model load + prefill) and warm inter-token budgets of a stream.
pub(crate) const COLD_START_SECS: u64 = 120;
pub(crate) const WARM_TOKEN_SECS: u64 = 180;
/// Verify-gate retries before completion is allowed with a warning.
pub(crate) const MAX_VERIFY_FIX_ATTEMPTS: u32 = 3;
/// Corrective nudges for text-only turns before the loop accepts the answer.
pub(crate) const MAX_NUDGES: u32 = 3;
/// Same-model authorization reframes after a refusal.
pub(crate) const MAX_REFUSAL_REFRAMES: u32 = 5;

/// What the driver does after a phase returns.
pub enum Flow {
    /// Fall through to the next phase.
    Next,
    /// Skip to the next iteration.
    Continue,
    /// Leave the iteration loop and finish.
    Break,
    /// Return this text from `autonomous_loop` immediately.
    Done(String),
}

/// Runs a phase and applies its [`Flow`] to the enclosing `for` loop.
macro_rules! step {
    ($e:expr) => {
        match $e {
            $crate::domain::ai::engine::agent_loop::Flow::Next => {}
            $crate::domain::ai::engine::agent_loop::Flow::Continue => continue,
            $crate::domain::ai::engine::agent_loop::Flow::Break => break,
            $crate::domain::ai::engine::agent_loop::Flow::Done(s) => return Ok(s),
        }
    };
}
pub(crate) use step;

/// Same as [`step!`] for a phase that itself returns `Result<Flow>`.
macro_rules! sub {
    ($e:expr) => {
        match $e {
            $crate::domain::ai::engine::agent_loop::Flow::Next => {}
            other => return Ok(other),
        }
    };
}
pub(crate) use sub;

/// `step!` for loops inside a phase that itself returns `Result<Flow>`.
macro_rules! lstep {
    ($e:expr) => {
        match $e {
            $crate::domain::ai::engine::agent_loop::Flow::Next => {}
            $crate::domain::ai::engine::agent_loop::Flow::Continue => continue,
            $crate::domain::ai::engine::agent_loop::Flow::Break => break,
            $crate::domain::ai::engine::agent_loop::Flow::Done(s) => {
                return Ok($crate::domain::ai::engine::agent_loop::Flow::Done(s))
            }
        }
    };
}
pub(crate) use lstep;

/// Applies a [`Flow::Done`] from a pre-loop phase; other flows are ignored.
macro_rules! early {
    ($e:expr) => {
        if let $crate::domain::ai::engine::agent_loop::Flow::Done(s) = $e {
            return Ok(s);
        }
    };
}
pub(crate) use early;
