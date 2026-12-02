//! Lossless context memory (LCM).
//!
//! Every message is stored verbatim in SQLite (with an FTS5 mirror). The live
//! prompt stays bounded via [`Store::bounded_context`]; exact detail is fetched
//! on demand with [`Store::grep`], [`Store::recall`], [`Store::recall_range`]
//! and [`Store::expand`] instead of injecting a large blob into every prompt.

mod error;
mod schema;
mod store;
mod types;

#[cfg(test)]
mod tests;

pub use error::{Error, Result};
pub use store::{Store, REF_PREFIX};
pub use types::{estimate_tokens, Hit, Status, StoredMessage};
