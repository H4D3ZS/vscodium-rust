//! Mobile domain: iOS simulator/emulator lifecycle, Android SDK/scrcpy/logcat,
//! and the shared mobile toolchain detection.
//!
pub mod appstore; // App Store Connect API (ES256 JWT) — pure Rust, no Mac/Go
pub mod cloudbuild; // cloud iOS build via GitHub Actions (no Mac) — pure Rust
pub mod coredevice; // pure-Rust CoreDevice HEVC mirror core (RTP + HEVC)
pub mod credentials; // OS-native secure secret storage (ASC key, GitHub token)
pub mod frameworks; // x-platform detection + build/run model (Flutter/RN first)
pub mod ios_crosscompile; 
pub mod ios_package; 
pub mod ioscpy_bridge;
pub mod mobile_toolchain;
pub mod vphone_cli; // vphone-cli / Virtualization.framework iOS guests
pub mod wda_client;

pub mod ios_simulator;
pub mod ios_stream;
/// Listing simulators, so the native shell can see them.
pub mod sim_devices;
