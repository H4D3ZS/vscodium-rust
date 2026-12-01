//! Craft: study a website, have a coding agent build the user's own version, check it, call it ready.
//!
//! Native integration of craft-anything (`third_party/craft-anything`, MIT OR Apache-2.0), used as
//! a library in-process (no MCP server). Study and compare run through its engine behind the
//! off-by-default `craft` cargo feature (`engine_probe`); everything else here is plain Rust and
//! testable with a fake [`SiteProbe`] and a fake `AgentBackend`.
//!
//! * [`Craft`] is the small API: `study`, `start_build`, `check`, `status`.
//! * The builder is any `AgentBackend`: the built-in local agent or an ACP agent from the
//!   registry ([`AgentChoice`]). Its permission prompts are the ordinary ACP ones.
//! * [`tools`] is the curated five-tool set for the built-in agent loop.
//! * Builds are confined to `<workspace>/craft-out/<slug>/` ([`safety`]).

pub mod agent;
pub mod brief;
pub mod check;
pub mod probe;
pub mod runner;
pub mod safety;
pub mod tools;
pub mod types;

#[cfg(feature = "craft")]
pub mod engine_probe;

#[cfg(test)]
mod tests;

pub use agent::{AgentChoice, AgentFactory, RegistryAgents};
pub use probe::{SiteProbe, Source};
pub use runner::{BuildJob, Craft};
pub use safety::NOTICE;
pub use types::{BuildResult, CheckReport, Plan, Status, Step, StudyReport, Target, WidthScore};

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

/// The probe the app uses: craft-anything's engine when built with `--features craft`.
pub fn default_probe() -> Arc<dyn SiteProbe> {
    #[cfg(feature = "craft")]
    return Arc::new(engine_probe::EngineProbe::new());
    #[cfg(not(feature = "craft"))]
    return Arc::new(probe::Unavailable);
}

/// One shared [`Craft`] per workspace, so the panel and the agent tools see the same run.
pub fn shared(workspace: &Path) -> Craft {
    static ALL: OnceLock<Mutex<HashMap<PathBuf, Craft>>> = OnceLock::new();
    let mut all = ALL
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    all.entry(workspace.to_path_buf())
        .or_insert_with(|| {
            Craft::new(
                workspace.to_path_buf(),
                default_probe(),
                Arc::new(RegistryAgents::default()),
            )
        })
        .clone()
}
