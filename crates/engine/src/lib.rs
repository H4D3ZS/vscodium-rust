#![allow(unused_imports, dead_code, unused_variables)]
// Deliberately-allowed clippy lints for this domain/engine crate. The
// auto-fixable lints have been applied; what remains below is intentional and
// rewriting it would reduce clarity, not improve the product. Correctness- and
// performance-affecting lints are fixed in code, never allowed here.
//   - if_same_then_else: self-documenting model/mode branches that currently
//     share a value (e.g. several model families default to the same context
//     window) but are listed explicitly so each case is greppable.
//   - too_many_arguments / type_complexity: engine entry points and callback
//     types that thread many parameters.
//   - manual_strip / needless_range_loop / should_implement_trait: intentional
//     in a handful of parser/index hot paths.
//   - doc_lazy_continuation / empty_line_after_doc_comments: doc-comment style.
#![allow(clippy::if_same_then_else)]
#![allow(clippy::too_many_arguments)]
#![allow(clippy::type_complexity)]
#![allow(clippy::manual_strip)]
#![allow(clippy::needless_range_loop)]
#![allow(clippy::should_implement_trait)]
#![allow(clippy::doc_lazy_continuation)]
#![allow(clippy::empty_line_after_doc_comments)]


mod state;
pub use state::EditorState;
pub mod services;
pub use services::AppServices;
pub mod event_sink;
pub use event_sink::EventSink;
pub mod infrastructure;
pub mod vega;
// ── Overhaul shims (services/workspace/compat batch) — deleted in A1 cleanup.
pub(crate) use domain::compat::antigravity_compat;
pub(crate) use infrastructure::airi_bridge;
mod attachment_manager_stub;
pub(crate) use attachment_manager_stub as attachment_manager;
pub(crate) use domain::compat::cursor_compat;
pub(crate) use domain::compat::workspace_compat;
pub(crate) use domain::extensions::hermes_skills;
pub(crate) use domain::extensions::module_registry;
pub(crate) use domain::extensions::skill_audit;
pub(crate) use domain::extensions::skill_store;
pub(crate) use domain::workspace::ide_shell;
pub(crate) use domain::workspace::kairos;
pub use domain::workspace::specs_db;
pub(crate) use domain::workspace::test_runner_service;
pub(crate) use domain::workspace::visual_lab;
pub(crate) use domain::workspace::workers;
pub(crate) use infrastructure::ghost_runtime;
pub use infrastructure::system_profile;
// ── Overhaul shims (infrastructure batch) — deleted in the A1 cleanup commit.
pub use infrastructure::browser;
pub(crate) use infrastructure::mcp_client;
pub(crate) use infrastructure::mcp_registry;
pub(crate) use infrastructure::mcp_resolver;
pub(crate) use infrastructure::mcp_server;
pub(crate) use infrastructure::performance;
pub use infrastructure::process_ext;
pub use infrastructure::process_registry;
pub(crate) use infrastructure::vfs_bridge;

pub mod domain;
// ── Overhaul shims: old flat-module paths re-exported from their new DDD homes.
// Deleted in the A1 cleanup commit. See ARCHITECTURE.md.
pub(crate) use domain::ai::agent_harness;
pub(crate) use domain::ai::ai_prompts;
pub use domain::ai::ane;
pub use domain::ai::ane_inference;
pub use domain::ai::engine as ai_engine;
pub use domain::ai::gpu_offload;
pub(crate) use domain::ai::hades_harness;
pub(crate) use domain::ai::image_gen;
pub use domain::ai::model_manager;
pub use domain::ai::optimized_inference;
pub(crate) use domain::ai::rules_engine;
pub(crate) use domain::ai::streaming_tool_executor;
pub(crate) use domain::ai::task_planner;
pub use domain::ai::tool_aliases;
pub(crate) use domain::ai::tool_invoker;
pub(crate) use domain::ai::vision_sidecar;
pub(crate) use domain::ai::workflow_engine;
pub use domain::correlation;
pub(crate) use domain::editor::lsp;
pub(crate) use domain::editor::lsp_bundle;
pub(crate) use domain::editor::lsp_catalog;
pub(crate) use domain::editor::lsp_manager;
pub(crate) use domain::editor::lsp_router;
pub(crate) use domain::extensions::context_key;
pub(crate) use domain::extensions::keybindings;
pub(crate) use domain::extensions::marketplace;
pub use domain::fingerprint;
pub(crate) use domain::indexing::ann_index;
pub(crate) use domain::indexing::code_bloat_enforcer;
pub(crate) use domain::indexing::context_indexer;
pub(crate) use domain::indexing::embeddings;
pub(crate) use domain::indexing::knowledge_distiller;
pub(crate) use domain::indexing::ripgrep_search;
pub(crate) use domain::indexing::structural_blueprints;
pub use domain::indexing::symbols;
pub use domain::indexing::vector_indexer;
pub use domain::memory::aim_store;
pub use domain::memory::context_quantizer;
pub(crate) use domain::memory::memory_layer;
pub use domain::memory::memory_offload;
pub use domain::memory::memory_optimizer;
pub(crate) use domain::memory::memory_store;
pub(crate) use domain::mobile::ios_simulator;
pub(crate) use domain::mobile::ios_stream;
pub use domain::security::apex_orchestrator;
pub use domain::security::apex_red_team;
pub(crate) use domain::security::chunk_secrets;
pub use domain::security::finding_ledger;
pub use domain::security::intercept_proxy;
pub use domain::security::intruder;
pub use domain::security::oast;
pub use domain::security::pentest_executor;
pub use domain::security::pentest_report;
pub use domain::security::pentest_scope;
pub use domain::security::probe_engine;
pub use domain::security::repeater;
pub use domain::security::sec_distro;
pub(crate) use domain::security::security_distiller;
pub(crate) use domain::security::security_generators;
pub(crate) use domain::security::security_native;
pub(crate) use domain::security::security_patterns;
pub use domain::tools as ai_tools;
pub(crate) use domain::vcs::git;
pub(crate) use domain::vcs::git_checkpoints;
pub(crate) use domain::vcs::patch_engine;
pub(crate) use domain::vcs::semantic_firewall;
pub(crate) use domain::vcs::shadow_workspace;
pub mod kortex_bin;
pub mod akashic;
pub mod kortex_gac;
pub mod kortex_harness;
pub mod kortex_kvcache;
pub mod kortex_retrieval;
pub mod kortex_vfs;
pub mod remote_bridge;

// ═══ APEX Intelligence Framework ═══
mod architecture;

/// Stop long-lived child processes the engine owns. Call once when the app
/// window closes, otherwise the llama-server (often many GB of RAM/VRAM)
/// outlives the IDE.
pub async fn shutdown() {
    if let Err(e) = kortex_gac::stop_server() {
        eprintln!("[shutdown] kortex_gac stop_server failed: {e}");
    }
    let _ = kortex_kvcache::kortex_kvcache_stop().await;
    let _ = kortex_retrieval::stop().await;
    akashic::stop();
}
