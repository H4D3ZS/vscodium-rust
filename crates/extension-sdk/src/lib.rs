//! SDK for vscodium-rust native extensions (`.rs-vsix`).
//!
//! ```ignore
//! use extension_sdk::{extension, Context, Level};
//!
//! #[extension]
//! fn activate(ctx: &mut Context) -> Result<(), String> {
//!     ctx.command("hello.say", "Say hello", |api| api.notify(Level::Info, "hi"))?;
//!     ctx.status_item("hello.status", "Hello", Some("running"))
//! }
//! ```
//!
//! The extension is a normal binary. The IDE spawns it (sandboxed) and talks
//! to it over stdin/stdout, so **never print to stdout**; use `eprintln!`.

mod api;
mod runtime;

pub use api::{Api, Context};
pub use extension_protocol::{CompletionItem, Diagnostic, Level, Severity, PROTOCOL_VERSION};
pub use extension_sdk_macros::extension;
pub use runtime::run;
