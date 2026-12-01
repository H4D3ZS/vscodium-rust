//! Plain data shared by the runner, the agent tools and the panel.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// The four steps the panel shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Step {
    #[default]
    Study,
    Build,
    Check,
    Ready,
}

/// What is being rebuilt. Websites only for now (apps and games need craft-anything's heavier
/// engines; see docs/craft.md).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Target {
    Website(String),
}

impl Target {
    pub fn label(&self) -> &str {
        match self {
            Target::Website(url) => url,
        }
    }
}

/// What the user wants built, and where.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    pub target: Target,
    /// Free text on what the user wants (their own version, their own content).
    pub goal: String,
    /// `<workspace>/craft-out/<slug>`: the only place a build writes.
    pub output_dir: PathBuf,
    pub widths: Vec<u32>,
    /// Refinement rounds after the first build.
    pub max_rounds: u32,
    /// Stop refining once the build is at least this alike (percent).
    pub good_enough: f64,
}

/// What a study left in `<output_dir>/reference/`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StudyReport {
    pub reference_dir: PathBuf,
    pub widths: Vec<u32>,
    /// File names found in the capture (screenshots, blueprint, notes).
    pub files: Vec<String>,
}

/// What a build produced.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BuildResult {
    pub site_dir: PathBuf,
    pub rounds: u32,
    pub agent: String,
}

/// How alike the build and the original look at one width.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WidthScore {
    pub width: u32,
    /// 0..=100.
    pub similarity: f64,
    pub original: PathBuf,
    pub built: PathBuf,
}

/// One comparison round.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CheckReport {
    pub round: u32,
    pub scores: Vec<WidthScore>,
    /// Mean of the scores (0 when nothing could be compared).
    pub overall: f64,
    pub passed: bool,
    /// Plain-words differences, fed back to the builder.
    pub notes: Vec<String>,
}

/// A snapshot for the panel and `craft_status`.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Status {
    pub step: Step,
    pub running: bool,
    pub message: String,
    pub target: Option<String>,
    pub agent: Option<String>,
    pub round: u32,
    pub study: Option<StudyReport>,
    pub checks: Vec<CheckReport>,
    pub build: Option<BuildResult>,
    /// Last lines of what the agent said or did.
    pub log: Vec<String>,
    /// Permission prompts waiting for the user (resolved with `Craft::resolve_permission`).
    pub permissions: Vec<crate::domain::acp::PermissionPrompt>,
}
