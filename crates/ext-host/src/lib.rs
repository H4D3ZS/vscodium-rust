//! Native extension host: runs `.rs-vsix` extensions (Rust source built
//! locally) as sandboxed child processes behind a capability-gated IPC API.
//!
//! * `extension-protocol` defines the wire format and package format.
//! * `builder` compiles approved source with the user's `cargo`.
//! * `process` supervises one extension process (handshake, timeouts, crash isolation).
//! * `gate` enforces capabilities; `sandbox` applies the OS sandbox.

mod approvals;
mod builder;
mod gate;
mod manager;
mod process;
pub mod sandbox;
mod services;

pub use approvals::Approvals;
pub use builder::Builder;
pub use extension_protocol::package::{pack, sha256_hex, tree_hash, unpack, verify, Manifest};
pub use extension_protocol::{Call, Capability, CompletionItem, Diagnostic, Level, Reply, Severity, PROTOCOL_VERSION};
pub use gate::{CommandInfo, Gate, Notification, Outputs, StatusItem};
pub use manager::{Entry, ExtensionManager, HostConfig, Status};
pub use process::{ExtensionProcess, ProcConfig};
pub use services::{sandbox_path, HttpFetcher, Services, SettingsSource};
