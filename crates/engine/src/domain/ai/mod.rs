//! AI domain: the Sentient engine, tool registry/invocation, model management,
//! ANE acceleration, local-backend offloading, agent/MCTS harnesses, and vision.
//!
//! NOTE: ai_engine.rs (7.2K LOC) and ai_tools.rs (8.5K LOC) are slated to be
//! split into focused submodules — see docs/architecture.md

pub mod abstain;
pub mod agent_harness;
pub mod authorization;
pub mod cascade;
pub use core_kit::env_flag;
pub mod ai_prompts;
pub mod ane;
pub mod ane_inference;
pub mod approval_bridge;
pub mod context_budget;
pub mod engine;
pub mod gpu_offload;
pub mod grounding;
pub mod hades_harness;
pub mod hard_policy;
pub mod image_gen;
pub mod inline_completion;
pub mod lemonade;
pub mod local_runtime;
pub mod mcp_names;
pub mod memory_budget;
pub mod model_manager;
pub mod optimized_inference;
pub mod provenance;
pub mod reliability;
pub mod reliability_stats;
pub mod rules_engine;
pub mod run_policy;
pub mod semantic_cache;
pub mod state_ledger;
pub mod streaming_tool_executor;
pub mod task_planner;
pub mod thinking_handler;
pub mod tool_aliases;
pub mod tool_invoker;
pub mod verify;
pub mod vision_sidecar;
pub mod workflow_engine;
