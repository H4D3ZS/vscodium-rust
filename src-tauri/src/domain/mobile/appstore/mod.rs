//! App Store Connect — pure-Rust client for Apple's cloud iOS services.
//!
//! This is the foundation of the Rust iOS cloud toolchain (the capability set
//! reimplemented from ios-builder, minus any Mac or external service): once we
//! can authenticate to App Store Connect, build upload, TestFlight, cert/profile
//! provisioning, and App Store submission all follow from the same client.
//!
//! Everything here is Tauri-independent and testable without a device, a Mac, or
//! a live Apple account — authentication is ES256 JWT signing, and request
//! construction and response parsing are pure.

mod client;
mod models;
mod token;

pub use client::{AscClient, ASC_BASE_URL};
pub use models::{
    App, AppAttributes, AscError, AscErrorResponse, AscListResponse, AscSingleResponse, Build,
    BuildAttributes, PagingLinks,
};
pub use token::{AscApiKey, MAX_TOKEN_LIFETIME_SECS};
