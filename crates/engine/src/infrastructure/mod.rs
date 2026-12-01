//! Infrastructure layer: external-world adapters — processes, sockets, files,
//! browsers, MCP transport, system metrics. No business logic here.
//! See ARCHITECTURE.md.

pub mod browser;
pub mod mcp_client;
pub mod mcp_registry;
pub mod mcp_resolver;
pub mod mcp_server;
pub mod performance;
pub mod platform;
pub mod process_ext;
pub mod process_registry;
pub mod vfs_bridge;
pub mod airi_bridge;
pub mod binary_analyzer;
pub mod ghost_runtime;
pub mod system_profile;
