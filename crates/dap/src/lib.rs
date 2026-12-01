//! Debug Adapter Protocol client. Pure Rust, no bundled adapters: each adapter
//! is resolved from the user's machine and described by an [`Adapter`].

pub mod adapters;
pub mod client;
pub mod defaults;
pub mod error;
pub mod events;
pub mod framing;
pub mod launch_json;
pub mod pipe;
pub mod session;
pub mod subst;
pub mod transport;
pub mod trust;
pub mod types;

pub use error::{DapError, Result};
pub use session::{Session, StartSpec};
pub use transport::Adapter;
pub use types::*;
