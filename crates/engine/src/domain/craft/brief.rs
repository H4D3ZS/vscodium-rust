//! The prompts the builder gets. Short on purpose: the study's files carry the detail.

use super::types::{CheckReport, Plan};

/// Where the agent writes the site, relative to the build's output folder (its root).
pub const SITE_DIR: &str = "site";
/// Where the study is kept, relative to the output folder.
pub const REFERENCE_DIR: &str = "reference";

/// First build: from the study to a static site.
pub fn first_build(plan: &Plan) -> String {
    let widths = plan
        .widths
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "Build the user's own version of {target}.\n\
         Goal: {goal}\n\n\
         Clean room rules: work only from `{REFERENCE_DIR}/` (screenshots at {widths} px, `capture.json` and \
         `README.md` with layout and design tokens). Do not fetch the original site, and do not copy its text, \
         logos, images or branding: write your own placeholder content and assets.\n\
         Write a static site (plain HTML/CSS/JS, no build step) into `{SITE_DIR}/`, with `{SITE_DIR}/index.html` \
         as the start page. Stay inside this folder. When finished, say so in one line.",
        target = plan.target.label(),
        goal = if plan.goal.trim().is_empty() { "match the layout and feel of the studied site" } else { plan.goal.trim() },
    )
}

/// A refinement round: what the check measured.
pub fn refine(report: &CheckReport) -> String {
    let mut s = format!("The check found the build {:.0}% alike (round {}). Fix the differences, then say so in one line.\n", report.overall, report.round);
    for sc in &report.scores {
        s.push_str(&format!("- at {} px: {:.0}% alike (compare `{REFERENCE_DIR}/screenshot-{}.png` with your page)\n", sc.width, sc.similarity, sc.width));
    }
    for n in &report.notes {
        s.push_str(&format!("- {n}\n"));
    }
    s
}
