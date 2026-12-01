//! claude-bug-bounty (github.com/shuvonsec/claude-bug-bounty, MIT) as a guarded
//! MCP harness. Its stdio server runs from an isolated venv; every tool call
//! goes through the shared scope guard with [`policy::BugBountyPolicy`].

pub mod policy;
pub mod preset;

#[cfg(test)]
mod tests;
