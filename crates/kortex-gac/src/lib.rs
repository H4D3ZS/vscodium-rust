//! GAC (geometry-aware consolidation) tensor placement and `llama-server`
//! launcher.
//!
//!   1. `profiler::profile_gguf` reads a GGUF, computes (d_bar, d_eff, rho)
//!      per weight tensor from a row sample, and writes a `<model>.geometry.aim`
//!      JSON profile.
//!   2. `planner::plan_tiers` applies the routing rule to that profile against
//!      a VRAM budget and returns a `TierPlan` (which tensors go to GPU, which
//!      to CPU as `--override-tensor` rules).
//!   3. `launcher::launch` spawns `llama-server` with the plan's flags.
//!
//! The placement heuristic is an experiment; it has not been benchmarked
//! against plain `--n-gpu-layers` in this repository.

mod api;
mod argv;
pub mod launcher;
mod local_ggufs;
pub mod planner;
pub mod profiler;
mod server_bin;
pub mod theory;
pub mod types;

pub use api::*;
pub use argv::{build_argv, LaunchOpts};
pub use launcher::{
    await_healthy, current_server_info, launch, server_log_tail, stop_server, RunningInfo,
};
pub use local_ggufs::{kortex_gac_list_local_ggufs, LocalGguf};
pub use server_bin::resolve_server_binary;
pub use planner::{plan_tiers, render_args};
pub use profiler::{default_profile_path, profile_gguf, read_profile, write_profile};
pub use types::{
    Geometry, GeometryProfile, GlobalStats, MoeMeta, PlanOptions, ProfilerConfig, Regime,
    RoutingCounts, TensorGeometry, TensorOverride, TierBuffer, TierPlan,
};
