//! OpenCyber (github.com/mitkox/opencyber) integration for *authorized* bug
//! bounty and pentest work. Every MCP call to it passes [`guard::ScopeGuard`].

pub mod argv;
mod argv_table;
pub mod docker;
pub mod engagement;
mod engine_api;
pub mod evidence;
pub mod guard;
mod policy;
pub mod preset;
pub mod scope;
pub mod target;

#[cfg(test)]
mod tests_evidence;
#[cfg(test)]
mod tests_guard;
#[cfg(test)]
mod tests_mcp;
#[cfg(test)]
mod tests_policy;
#[cfg(test)]
mod tests_preset;
#[cfg(test)]
mod tests_scope;
