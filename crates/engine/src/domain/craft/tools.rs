//! The five agent tools for the built-in loop (craft-anything's MCP server has ~320; the owner
//! found that too slow and too token-hungry). Registered only with `--features craft`.
//!
//! | tool | does |
//! |---|---|
//! | `craft_study`  | photograph a public website at 3 widths into `craft-out/<slug>/reference/` |
//! | `craft_build`  | `agent: "builtin"` returns the brief so the calling loop builds with its own file tools; an ACP agent id starts that agent in the background |
//! | `craft_check`  | photograph the build, compare per width, return scores and differences |
//! | `craft_status` | the current step, scores and last log lines |
//! | `craft_ready`  | accept the build after a check; returns where it is |

use super::agent::AgentChoice;
use super::types::{Status, Target};
use super::{brief, safety, shared};
use crate::domain::tools::ToolDefinition;
use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use std::path::Path;

pub const NAMES: [&str; 5] = [
    "craft_study",
    "craft_build",
    "craft_check",
    "craft_status",
    "craft_ready",
];

pub fn definitions() -> Vec<ToolDefinition> {
    let td = |name: &str, desc: &str, props: Value, required: &[&str]| ToolDefinition {
        name: name.into(),
        description: desc.into(),
        input_schema: json!({ "type": "object", "properties": props, "required": required }),
    };
    vec![
        td("craft_study", "Study a public website (screenshots at 3 widths + layout blueprint) before rebuilding it as the user's own version. The user must have the right to study it.",
            json!({ "url": { "type": "string", "description": "http(s) address" } }), &["url"]),
        td("craft_build", "Start the build of the studied site. agent=builtin: returns the brief, you write craft-out/<slug>/site/ yourself. agent=<ACP id>: that agent builds in the background.",
            json!({ "agent": { "type": "string", "description": "builtin or an ACP agent id" }, "goal": { "type": "string", "description": "what the user wants" } }), &[]),
        td("craft_check", "Compare the built site with the original at each width; returns similarity and differences.", json!({}), &[]),
        td("craft_status", "Current craft step, scores and recent log.", json!({}), &[]),
        td("craft_ready", "Accept the build after a check and return where it is.", json!({}), &[]),
    ]
}

fn compact(s: &Status) -> Value {
    let last = s.checks.last();
    json!({
        "step": s.step, "running": s.running, "message": s.message, "target": s.target, "agent": s.agent,
        "overall": last.map(|c| c.overall.round()),
        "scores": last.map(|c| c.scores.iter().map(|w| json!({"width": w.width, "similarity": w.similarity.round()})).collect::<Vec<_>>()),
        "notes": last.map(|c| c.notes.clone()),
        "log": s.log.iter().rev().take(5).rev().collect::<Vec<_>>(),
    })
}

pub async fn handle(workspace: &Path, name: &str, args: Value) -> Result<Value> {
    let craft = shared(workspace);
    let text = |k: &str| {
        args.get(k)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
    };
    match name {
        "craft_study" => {
            let url = text("url").ok_or_else(|| anyhow!("missing url"))?;
            let report = craft
                .study(Target::Website(url.into()))
                .await
                .map_err(|e| anyhow!(e))?;
            Ok(
                json!({ "notice": safety::NOTICE, "reference_dir": report.reference_dir, "widths": report.widths, "files": report.files }),
            )
        }
        "craft_build" => {
            let plan = craft
                .plan()
                .ok_or_else(|| anyhow!("run craft_study first"))?;
            let plan = super::Plan {
                goal: text("goal").unwrap_or(&plan.goal).into(),
                ..plan
            };
            match text("agent").unwrap_or("builtin") {
                "builtin" => {
                    Ok(json!({ "brief": brief::first_build(&plan), "root": plan.output_dir }))
                }
                id => {
                    craft
                        .start_build(plan, AgentChoice::Acp(id.into()))
                        .await
                        .map_err(|e| anyhow!(e))?;
                    Ok(json!({ "started": id, "next": "poll craft_status" }))
                }
            }
        }
        "craft_check" => {
            let r = craft.check_latest().await.map_err(|e| anyhow!(e))?;
            Ok(
                json!({ "overall": r.overall.round(), "passed": r.passed, "scores": r.scores.iter().map(|w| json!({"width": w.width, "similarity": w.similarity.round()})).collect::<Vec<_>>(), "notes": r.notes }),
            )
        }
        "craft_status" => Ok(compact(&craft.status())),
        "craft_ready" => {
            let b = craft.mark_ready().map_err(|e| anyhow!(e))?;
            Ok(json!({ "ready": true, "site_dir": b.site_dir, "notice": safety::NOTICE }))
        }
        other => Err(anyhow!("unknown craft tool {other}")),
    }
}
