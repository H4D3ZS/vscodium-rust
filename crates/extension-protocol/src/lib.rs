//! Shared by the IDE extension host and the SDK: capability names, the IPC
//! wire protocol, and (feature `package`) the `.rs-vsix` package format.

mod capability;
pub mod wire;

#[cfg(feature = "package")]
pub mod package;

pub use capability::Capability;
pub use wire::*;
