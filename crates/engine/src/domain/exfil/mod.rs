//! Data-exfiltration and secret-leakage guards: SSRF-safe fetch, secret-path
//! deny-list, child-process env allowlist, keyring-backed API keys, redaction.
//!
//! Tier code calls [`approval`] to prompt the user; everything else here is
//! deterministic and does not depend on the model's judgment.

pub mod api_keys;
pub mod approval;
pub mod child_env;
pub mod ip_filter;
pub mod redaction;
pub mod safe_fetch;
pub mod secret_paths;
