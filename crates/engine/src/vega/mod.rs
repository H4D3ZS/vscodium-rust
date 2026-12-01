//! # APEX Vega — native web vulnerability scanner
//!
//! A pure-Rust scanner inspired by Subgraph Vega (EPL-1.0). Its detection logic
//! lives in `rules/` as native [`rules::ResponseRule`] and [`rules::InjectionRule`]
//! implementations, driven by the HTTP engine in `engine.rs` and `campaign.rs`.

pub mod campaign;
pub mod crawler;
pub mod engine;
pub mod error_based;
pub mod fingerprint;
pub mod modern;
pub mod model;
pub mod report;
pub mod rules;

pub use campaign::{list_modules, run_campaign, VegaModuleInfo, VegaScanOptions, VegaScanResult};
pub use crawler::{crawl, CrawlConfig};
pub use engine::ScanEngine;
pub use fingerprint::ResponseFingerprint;
pub use modern::{AiAssistConfig, ModernPayloadPack, VegaAiAssist};
pub use model::{
    Alert, FuzzableParam, HttpRequest, HttpResponse, ParamLocation, PathState,
    Severity,
};
