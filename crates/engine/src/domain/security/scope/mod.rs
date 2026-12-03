//! Shared engagement scope guard for authorized bug-bounty and pentest work.
//! OpenCyber and every other harness (claude-bug-bounty, ...) go through it:
//! one engagement file per workspace, scope matching with exclusions winning,
//! operator approval that any edit invalidates, safety tiers, per-target rate
//! limits, a circuit breaker and capped, redacted JSONL evidence.

pub mod approval;
pub mod engagement;
pub mod evidence;
pub mod file_target;
pub mod guard;
pub mod limits;
pub mod matcher;
pub mod probe_target;
pub mod recon_target;
pub mod scan_target;
pub mod redact;
pub mod target;
pub mod tier;
pub mod web_target;

#[cfg(test)]
pub(crate) mod tests;

pub use guard::{Guard, HarnessPolicy, Reviewed};
pub use matcher::Scope;
pub use tier::Tier;
