//! `re`: static reverse-engineering analyzers with evidence-backed findings.
//!
//! The methodology (evidence with provenance, explicit limitations, never
//! executing the target) follows REA, https://github.com/morluto/rea (MIT).
//! Everything here is pure Rust and read-only: a target is parsed, never run.

pub mod analyzer;
pub mod apk;
pub mod asar;
pub mod axml;
pub mod decompiler;
pub mod dex;
pub mod dotnet;
pub mod dotnet_meta;
pub mod electron;
pub mod firmware;
pub mod ghidra;
#[cfg(feature = "ida")]
pub mod ida;
pub mod js_scan;
pub mod model;
pub mod native;
pub mod native_indicators;
pub mod native_macho;
pub mod native_pe;
pub mod render;
pub mod util;

#[cfg(test)]
mod fixtures;
#[cfg(test)]
mod tests;

pub use analyzer::{analyze_cached, analyze_file, Analyzer};
pub use decompiler::{Decompiler, Locations};
pub use model::{Confidence, Evidence, Finding, Report, Severity, TargetKind};
