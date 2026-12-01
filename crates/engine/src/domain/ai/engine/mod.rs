//! AI engine: split from the 7.2K-LOC ai_engine.rs. One struct (`Sentient`),
//! impl blocks distributed across submodules.

pub mod agent_loop;
pub mod autonomous;
pub mod domain_tools;
pub mod guards;
pub mod subagent;
pub mod prefix_cache;
pub mod prompt;
#[cfg(test)]
mod loop_tests;
pub mod providers;
pub mod sentient;
pub mod streaming;
pub mod tool_hooks;
pub mod types;
pub mod policy_api;

pub use sentient::*;
pub use types::*;
