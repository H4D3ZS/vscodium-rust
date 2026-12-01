//! Check: photograph the build at the studied widths and compare with the study's pictures.

use super::brief::{REFERENCE_DIR, SITE_DIR};
use super::probe::{SiteProbe, Source};
use super::types::{CheckReport, Plan, WidthScore};

/// Runs one round. Blocking (it drives a browser): call it from `spawn_blocking`.
pub fn run_round(probe: &dyn SiteProbe, plan: &Plan, round: u32) -> Result<CheckReport, String> {
    let site = plan.output_dir.join(SITE_DIR);
    if !site.join("index.html").is_file() {
        return Ok(CheckReport {
            round,
            scores: vec![],
            overall: 0.0,
            passed: false,
            notes: vec![format!(
                "no `{SITE_DIR}/index.html` yet: the builder has not written the site"
            )],
        });
    }
    let reference = plan.output_dir.join(REFERENCE_DIR);
    let out = plan
        .output_dir
        .join("checks")
        .join(format!("round-{round}"));
    if out.exists() {
        std::fs::remove_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    }
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    probe.capture(&Source::Dir(site), &out, &plan.widths)?;

    let mut scores = Vec::new();
    let mut notes = Vec::new();
    for &width in &plan.widths {
        let name = format!("screenshot-{width}.png");
        let (original, built) = (reference.join(&name), out.join(&name));
        match probe.similarity(&original, &built) {
            Ok(similarity) => scores.push(WidthScore {
                width,
                similarity,
                original,
                built,
            }),
            Err(e) => notes.push(format!("{width} px could not be compared: {e}")),
        }
    }
    let overall = if scores.is_empty() {
        0.0
    } else {
        scores.iter().map(|s| s.similarity).sum::<f64>() / scores.len() as f64
    };
    let passed = notes.is_empty() && !scores.is_empty() && overall >= plan.good_enough;
    Ok(CheckReport {
        round,
        scores,
        overall,
        passed,
        notes,
    })
}
