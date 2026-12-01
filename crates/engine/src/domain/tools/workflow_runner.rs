//! `run_workflow` — execute a markdown workflow end to end.
//!
//! The plan model, parsing and run bookkeeping live in
//! `domain::services::workflow`, which is where the tests are. This is the tool
//! surface: load the named workflow, walk its steps, and record what happened.
//!
//! Each step is a sub-agent, exactly like the `task` tool, so a workflow costs
//! nothing structurally new — it is a saved sequence of the calls an agent could
//! have made by hand, with a record of how they went.

use anyhow::{anyhow, Result};
use serde_json::{json, Value};

use crate::domain::services::workflow::{self as wf, Step, StepState};

use super::registry::{push_activity, AiTools};

/// Ceiling on steps per run.
///
/// A workflow is a sequence of full agent loops; past this it is not a workflow
/// but a job, and it should be several runs so the user can see progress and
/// stop between them.
const MAX_STEPS: usize = 24;

impl AiTools {
    pub(crate) async fn handle_run_workflow(&self, args: Value) -> Result<Value> {
        let name = args
            .get("workflow")
            .or_else(|| args.get("name"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| anyhow!("run_workflow: missing 'workflow' (the file's name)"))?
            .to_string();

        // Same rule as sub-agents: a workflow inside a sub-agent would be a
        // fan-out of fan-outs.
        if crate::domain::ai::engine::autonomous::subagent_depth() >= 1 {
            return Ok(json!({
                "status": "rejected",
                "error": "sub-agents cannot run workflows"
            }));
        }

        let root = self.get_root_path();
        let Some(plan) = wf::load(&root, &name) else {
            // Naming what *is* available beats "not found": the model picked the
            // name from a listing that may be stale.
            let available: Vec<String> = wf::workflow_dirs(&root)
                .iter()
                .filter_map(|d| std::fs::read_dir(d).ok())
                .flatten()
                .filter_map(Result::ok)
                .filter_map(|e| {
                    let p = e.path();
                    (p.extension().and_then(|x| x.to_str()) == Some("md"))
                        .then(|| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
                        .flatten()
                })
                .collect();
            return Ok(json!({
                "status": "error",
                "error": format!("no workflow named {name:?}"),
                "available": available,
            }));
        };

        if plan.steps.is_empty() {
            return Ok(json!({
                "status": "error",
                "error": format!(
                    "workflow {name:?} has no steps — add `- ` bullets, or `## Parallel` \
                     followed by bullets for independent ones"
                ),
            }));
        }
        if plan.steps.len() > MAX_STEPS {
            return Ok(json!({
                "status": "error",
                "error": format!(
                    "workflow {name:?} has {} steps, over the {MAX_STEPS} cap — split it so \
                     progress is visible and stoppable",
                    plan.steps.len()
                ),
            }));
        }

        let state = self
            .editor_state
            .read()
            .ok()
            .and_then(|w| w.upgrade())
            .ok_or_else(|| anyhow!("run_workflow: editor state unavailable"))?;
        let engine = state.ai.engine.clone();
        drop(state);

        let child_depth = crate::domain::ai::engine::autonomous::subagent_depth() + 1;
        let model = crate::gpu_offload::operator_model();
        let operator_url = crate::gpu_offload::operator_url();

        push_activity(
            &self.activity_log,
            "workflow-start",
            json!({ "workflow": name, "steps": plan.steps.len(), "tasks": plan.task_count() }),
        );

        let now = || {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0)
        };
        let mut run = wf::Run::new(&plan, now());

        while let Some(i) = run.next_step() {
            run.start_step(i);
            let step = &plan.steps[i];
            push_activity(
                &self.activity_log,
                "workflow-step",
                json!({ "workflow": name, "step": i + 1, "of": plan.steps.len() }),
            );

            let outcome: Result<Vec<String>> = match step {
                Step::One(prompt) => {
                    let req = super::workflow_tools::subagent_request_for(
                        prompt.clone(),
                        model.clone(),
                        operator_url.clone(),
                    );
                    super::workflow_tools::run_subagent(engine.clone(), req, child_depth)
                        .await
                        .map(|r| vec![r])
                }
                Step::Parallel(prompts) => {
                    let mut running = Vec::with_capacity(prompts.len());
                    for p in prompts {
                        let req = super::workflow_tools::subagent_request_for(
                            p.clone(),
                            model.clone(),
                            operator_url.clone(),
                        );
                        running.push(super::workflow_tools::run_subagent(
                            engine.clone(),
                            req,
                            child_depth,
                        ));
                    }
                    let results = futures::future::join_all(running).await;
                    // One failure in a group fails the step: the next step was
                    // written assuming all of them happened.
                    let mut out = Vec::with_capacity(results.len());
                    let mut err = None;
                    for r in results {
                        match r {
                            Ok(v) => out.push(v),
                            Err(e) => {
                                err = Some(e);
                                break;
                            }
                        }
                    }
                    match err {
                        Some(e) => Err(e),
                        None => Ok(out),
                    }
                }
            };

            match outcome {
                Ok(results) => run.finish_step(i, results),
                Err(e) => {
                    run.fail_step(i, &e.to_string(), now());
                    break;
                }
            }
        }

        if !run.is_finished() {
            run.complete(now());
        }

        // Append to the history the Workflows panel reads.
        let path = wf::runs_path(None);
        let mut history = wf::load_runs(&path);
        history.push(run.clone());
        wf::save_runs(&path, &history);

        let (done, total) = run.progress();
        push_activity(
            &self.activity_log,
            "workflow-done",
            json!({ "workflow": name, "done": done, "of": total, "failed": run.failed() }),
        );

        Ok(json!({
            "status": if run.failed() { "error" } else { "success" },
            "workflow": name,
            "run_id": run.id,
            "completed_steps": done,
            "total_steps": total,
            "steps": run.steps.iter().enumerate().map(|(n, s)| json!({
                "step": n + 1,
                "state": match s.state {
                    StepState::Done => "done",
                    StepState::Failed => "failed",
                    StepState::Skipped => "skipped",
                    StepState::Running => "running",
                    StepState::Pending => "pending",
                },
                "prompts": s.prompts,
                "results": s.results,
                "error": s.error,
            })).collect::<Vec<_>>(),
        }))
    }
}
