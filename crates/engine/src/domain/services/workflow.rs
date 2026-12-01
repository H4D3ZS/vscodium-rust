//! Runnable workflows.
//!
//! The IDE already discovers markdown workflows under `.agents/workflows/` and
//! shows them with a step count — but nothing ever ran them. This makes that
//! format executable, which is a smaller change than introducing a second one:
//! the files people have already written become the input.
//!
//! The format is what the discovery code already implied, made explicit:
//!
//! ```markdown
//! # Review the diff
//!
//! - Summarise what changed and why
//! - Check the tests still cover the changed lines
//!
//! ## Parallel
//! - Look for error handling that swallows failures
//! - Look for anything that widens a trust boundary
//!
//! - Write the findings up, worst first
//! ```
//!
//! Bullets run in order, one sub-agent each. Bullets under a `## Parallel`
//! heading run together. Nothing else in the file matters to the runner, so a
//! workflow stays readable as a document.
//!
//! Deliberately **not** upstream's design: that is a TypeScript scripting
//! runtime (`CreateWorkflow`, `.dwf.ts`, a JS `agent()`/`pipeline()` API).
//! Porting a script host to drive three prompts would be a lot of machinery for
//! the same result, and the markdown is something a user can read.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Cap per parallel group, matching the sub-agent fan-out limit — a group
/// larger than that cannot be dispatched in one call anyway.
pub const MAX_PARALLEL_GROUP: usize = 6;

/// A workflow step.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Step {
    /// One sub-agent, and the next step waits for it.
    One(String),
    /// Independent tasks, dispatched together.
    Parallel(Vec<String>),
}

impl Step {
    /// Prompts this step will run.
    pub fn prompts(&self) -> Vec<&str> {
        match self {
            Step::One(p) => vec![p.as_str()],
            Step::Parallel(ps) => ps.iter().map(String::as_str).collect(),
        }
    }
}

/// A parsed workflow.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub name: String,
    pub description: String,
    pub steps: Vec<Step>,
}

impl Plan {
    /// Total sub-agent runs this plan will perform. The useful number for
    /// "is this going to take two minutes or twenty".
    pub fn task_count(&self) -> usize {
        self.steps.iter().map(|s| s.prompts().len()).sum()
    }
}

fn bullet(line: &str) -> Option<&str> {
    let t = line.trim_start();
    for marker in ["- ", "* ", "+ "] {
        if let Some(rest) = t.strip_prefix(marker) {
            let rest = rest.trim();
            // A markdown checkbox is still a step; an empty bullet is not.
            let rest = rest
                .strip_prefix("[ ] ")
                .or_else(|| rest.strip_prefix("[x] "))
                .or_else(|| rest.strip_prefix("[X] "))
                .unwrap_or(rest)
                .trim();
            return (!rest.is_empty()).then_some(rest);
        }
    }
    None
}

/// Is this heading opening a parallel group?
fn is_parallel_heading(line: &str) -> bool {
    let t = line.trim_start();
    if !t.starts_with('#') {
        return false;
    }
    let text = t.trim_start_matches('#').trim().to_lowercase();
    text == "parallel" || text.starts_with("parallel ") || text == "in parallel"
}

/// Parse a workflow document.
///
/// `name` comes from the caller (the filename), because a file's own `# title`
/// is prose and two workflows may share one.
pub fn parse(name: &str, markdown: &str) -> Plan {
    let mut steps: Vec<Step> = Vec::new();
    let mut description = String::new();
    // Bullets accumulate here while inside a `## Parallel` section.
    let mut group: Vec<String> = Vec::new();
    let mut in_parallel = false;

    let flush = |group: &mut Vec<String>, steps: &mut Vec<Step>| {
        if group.is_empty() {
            return;
        }
        // A one-item parallel group is just a step; emitting a fan-out of one
        // would spend a batch dispatch on nothing.
        if group.len() == 1 {
            steps.push(Step::One(group.remove(0)));
        } else {
            // Over the cap, the tail becomes sequential steps rather than
            // being silently dropped.
            let overflow: Vec<String> = if group.len() > MAX_PARALLEL_GROUP {
                group.split_off(MAX_PARALLEL_GROUP)
            } else {
                Vec::new()
            };
            steps.push(Step::Parallel(std::mem::take(group)));
            for extra in overflow {
                steps.push(Step::One(extra));
            }
            group.clear();
        }
    };

    for line in markdown.lines() {
        let trimmed = line.trim_start();

        if trimmed.starts_with('#') {
            let opening_parallel = is_parallel_heading(line);
            // Any heading ends the current group — including another
            // `## Parallel`, which starts a fresh one.
            flush(&mut group, &mut steps);
            in_parallel = opening_parallel;

            if description.is_empty() && !opening_parallel {
                let text = trimmed.trim_start_matches('#').trim();
                if !text.is_empty() {
                    description = text.to_string();
                }
            }
            continue;
        }

        if let Some(step) = bullet(line) {
            if in_parallel {
                group.push(step.to_string());
            } else {
                steps.push(Step::One(step.to_string()));
            }
            continue;
        }

        // Prose inside a parallel section closes it: the bullets after a
        // paragraph are a new list, not more of the same group.
        if !trimmed.is_empty() && in_parallel {
            flush(&mut group, &mut steps);
            in_parallel = false;
        }
    }
    flush(&mut group, &mut steps);

    Plan {
        name: name.to_string(),
        description,
        steps,
    }
}

/// Directories a workflow may live in — the same ones discovery already scans.
pub fn workflow_dirs(workspace_root: &Path) -> Vec<PathBuf> {
    vec![
        workspace_root.join(".agents").join("workflows"),
        workspace_root.join(".agent").join("workflows"),
    ]
}

/// Load one workflow by name.
pub fn load(workspace_root: &Path, name: &str) -> Option<Plan> {
    for dir in workflow_dirs(workspace_root) {
        let path = dir.join(format!("{name}.md"));
        if let Ok(text) = std::fs::read_to_string(&path) {
            return Some(parse(name, &text));
        }
    }
    None
}

/// How one step turned out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepState {
    #[default]
    Pending,
    Running,
    Done,
    Failed,
    /// Not attempted because an earlier step failed.
    Skipped,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepRun {
    pub prompts: Vec<String>,
    pub state: StepState,
    /// One result per prompt, in the same order.
    #[serde(default)]
    pub results: Vec<String>,
    #[serde(default)]
    pub error: Option<String>,
}

/// One execution of a workflow.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Run {
    pub id: String,
    pub workflow: String,
    pub started_at: i64,
    #[serde(default)]
    pub finished_at: Option<i64>,
    pub steps: Vec<StepRun>,
}

impl Run {
    pub fn new(plan: &Plan, now: i64) -> Self {
        Self {
            id: format!("run-{now}-{}", plan.name),
            workflow: plan.name.clone(),
            started_at: now,
            finished_at: None,
            steps: plan
                .steps
                .iter()
                .map(|s| StepRun {
                    prompts: s.prompts().into_iter().map(String::from).collect(),
                    state: StepState::Pending,
                    results: Vec::new(),
                    error: None,
                })
                .collect(),
        }
    }

    /// Index of the next step to run, or `None` when the run is over.
    ///
    /// Stops at the first failure rather than carrying on: a later step is
    /// written assuming the earlier one happened.
    pub fn next_step(&self) -> Option<usize> {
        if self.steps.iter().any(|s| s.state == StepState::Failed) {
            return None;
        }
        self.steps.iter().position(|s| s.state == StepState::Pending)
    }

    pub fn start_step(&mut self, i: usize) {
        if let Some(s) = self.steps.get_mut(i) {
            s.state = StepState::Running;
        }
    }

    pub fn finish_step(&mut self, i: usize, results: Vec<String>) {
        if let Some(s) = self.steps.get_mut(i) {
            s.state = StepState::Done;
            s.results = results;
        }
    }

    /// Fail step `i` and mark everything after it skipped, so the record shows
    /// what never ran rather than leaving it pending forever.
    pub fn fail_step(&mut self, i: usize, error: &str, now: i64) {
        if let Some(s) = self.steps.get_mut(i) {
            s.state = StepState::Failed;
            s.error = Some(error.to_string());
        }
        for s in self.steps.iter_mut().skip(i + 1) {
            if s.state == StepState::Pending {
                s.state = StepState::Skipped;
            }
        }
        self.finished_at = Some(now);
    }

    pub fn complete(&mut self, now: i64) {
        self.finished_at = Some(now);
    }

    pub fn is_finished(&self) -> bool {
        self.finished_at.is_some()
    }

    pub fn failed(&self) -> bool {
        self.steps.iter().any(|s| s.state == StepState::Failed)
    }

    /// Progress as (done, total).
    pub fn progress(&self) -> (usize, usize) {
        (
            self.steps
                .iter()
                .filter(|s| s.state == StepState::Done)
                .count(),
            self.steps.len(),
        )
    }
}

pub fn runs_path(session_dir: Option<&Path>) -> PathBuf {
    let dir = session_dir
        .map(|d| d.to_path_buf())
        .or_else(|| dirs::home_dir().map(|h| h.join(".vscodium-rust")))
        .unwrap_or_else(|| PathBuf::from("."));
    dir.join("workflow-runs.json")
}

/// How many runs to keep. Each holds every sub-agent's full answer, so an
/// unbounded history is a growing file of transcripts.
pub const MAX_RUNS_KEPT: usize = 50;

pub fn load_runs(path: &Path) -> Vec<Run> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn save_runs(path: &Path, runs: &[Run]) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    // Newest kept, oldest dropped.
    let keep: Vec<&Run> = runs.iter().rev().take(MAX_RUNS_KEPT).rev().collect();
    let Ok(json) = serde_json::to_string(&keep) else {
        return;
    };
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, json).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = r#"
# Review the diff

Some prose that is not a step.

- Summarise what changed and why
- Check the tests still cover the changed lines

## Parallel
- Look for error handling that swallows failures
- Look for anything that widens a trust boundary

## Report
- Write the findings up, worst first
"#;

    #[test]
    fn parses_sequential_and_parallel_sections() {
        let p = parse("review", DOC);
        assert_eq!(p.name, "review");
        assert_eq!(p.description, "Review the diff");
        assert_eq!(
            p.steps,
            vec![
                Step::One("Summarise what changed and why".into()),
                Step::One("Check the tests still cover the changed lines".into()),
                Step::Parallel(vec![
                    "Look for error handling that swallows failures".into(),
                    "Look for anything that widens a trust boundary".into(),
                ]),
                Step::One("Write the findings up, worst first".into()),
            ]
        );
        // Four steps, five sub-agent runs.
        assert_eq!(p.steps.len(), 4);
        assert_eq!(p.task_count(), 5);
    }

    #[test]
    fn a_plain_checklist_is_a_valid_workflow() {
        // The format people already have: a title and bullets.
        let p = parse("simple", "# Do the thing\n\n- step one\n- step two\n");
        assert_eq!(p.steps.len(), 2);
        assert_eq!(p.task_count(), 2);
        assert_eq!(p.description, "Do the thing");
    }

    #[test]
    fn bullet_markers_and_checkboxes_are_all_accepted() {
        let p = parse("x", "- a\n* b\n+ c\n- [ ] d\n- [x] e\n");
        assert_eq!(p.task_count(), 5);
        assert_eq!(p.steps[3], Step::One("d".into()));
        assert_eq!(p.steps[4], Step::One("e".into()));
    }

    #[test]
    fn empty_bullets_and_prose_are_not_steps() {
        let p = parse("x", "# T\n\nJust a paragraph.\n\n-\n- \n-    \n");
        assert!(p.steps.is_empty(), "{:?}", p.steps);
        assert_eq!(p.task_count(), 0);
    }

    #[test]
    fn a_one_item_parallel_group_collapses_to_a_single_step() {
        // A fan-out of one would spend a batch dispatch on nothing.
        let p = parse("x", "## Parallel\n- only one\n");
        assert_eq!(p.steps, vec![Step::One("only one".into())]);
    }

    #[test]
    fn an_oversized_group_overflows_into_sequential_steps() {
        // Silently dropping the tail would run a workflow that is not the one
        // the user wrote.
        let bullets: String = (0..MAX_PARALLEL_GROUP + 2)
            .map(|i| format!("- task {i}\n"))
            .collect();
        let p = parse("x", &format!("## Parallel\n{bullets}"));
        assert_eq!(p.task_count(), MAX_PARALLEL_GROUP + 2, "nothing lost");
        match &p.steps[0] {
            Step::Parallel(v) => assert_eq!(v.len(), MAX_PARALLEL_GROUP),
            other => panic!("expected a group, got {other:?}"),
        }
        assert_eq!(p.steps.len(), 3);
        assert_eq!(p.steps[1], Step::One(format!("task {MAX_PARALLEL_GROUP}")));
    }

    #[test]
    fn prose_or_a_heading_closes_a_parallel_group() {
        // Bullets after a paragraph are a new list, not more of the group.
        let p = parse(
            "x",
            "## Parallel\n- a\n- b\n\nNow sequentially:\n\n- c\n- d\n",
        );
        assert_eq!(
            p.steps,
            vec![
                Step::Parallel(vec!["a".into(), "b".into()]),
                Step::One("c".into()),
                Step::One("d".into()),
            ]
        );

        // A second `## Parallel` starts a fresh group rather than extending.
        let p = parse("x", "## Parallel\n- a\n- b\n## Parallel\n- c\n- d\n");
        assert_eq!(
            p.steps,
            vec![
                Step::Parallel(vec!["a".into(), "b".into()]),
                Step::Parallel(vec!["c".into(), "d".into()]),
            ]
        );
    }

    #[test]
    fn parallel_headings_are_recognised_at_any_level() {
        for heading in ["# Parallel", "## parallel", "### In Parallel", "## Parallel checks"] {
            let p = parse("x", &format!("{heading}\n- a\n- b\n"));
            assert_eq!(
                p.steps,
                vec![Step::Parallel(vec!["a".into(), "b".into()])],
                "{heading}"
            );
        }
        // An unrelated heading does not open a group.
        let p = parse("x", "## Steps\n- a\n- b\n");
        assert_eq!(p.steps.len(), 2);
    }

    #[test]
    fn a_run_walks_its_steps_in_order() {
        let plan = parse("review", DOC);
        let mut run = Run::new(&plan, 100);
        assert_eq!(run.progress(), (0, 4));
        assert!(!run.is_finished());

        for expected in 0..4 {
            let i = run.next_step().expect("another step");
            assert_eq!(i, expected);
            run.start_step(i);
            run.finish_step(i, vec!["ok".into()]);
        }
        assert!(run.next_step().is_none());
        run.complete(200);
        assert!(run.is_finished());
        assert!(!run.failed());
        assert_eq!(run.progress(), (4, 4));
    }

    #[test]
    fn a_failure_stops_the_run_and_records_what_never_ran() {
        // A later step is written assuming the earlier one happened, so
        // carrying on would produce confident nonsense.
        let plan = parse("review", DOC);
        let mut run = Run::new(&plan, 100);
        run.start_step(0);
        run.fail_step(0, "operator unreachable", 150);

        assert!(run.next_step().is_none(), "no further steps");
        assert!(run.failed());
        assert!(run.is_finished());
        assert_eq!(run.steps[0].state, StepState::Failed);
        assert_eq!(run.steps[0].error.as_deref(), Some("operator unreachable"));
        // The rest is recorded as skipped, not left pending forever.
        assert!(run.steps[1..]
            .iter()
            .all(|s| s.state == StepState::Skipped));
        assert_eq!(run.progress(), (0, 4));
    }

    #[test]
    fn a_parallel_step_keeps_one_result_per_prompt() {
        let plan = parse("x", "## Parallel\n- a\n- b\n");
        let mut run = Run::new(&plan, 1);
        assert_eq!(run.steps[0].prompts, vec!["a", "b"]);
        run.start_step(0);
        run.finish_step(0, vec!["answer a".into(), "answer b".into()]);
        assert_eq!(run.steps[0].results.len(), 2);
    }

    #[test]
    fn run_history_round_trips_and_is_capped() {
        let dir = std::env::temp_dir().join(format!("wf-runs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("workflow-runs.json");

        let plan = parse("x", "- a\n");
        let runs: Vec<Run> = (0..MAX_RUNS_KEPT + 10)
            .map(|i| Run::new(&plan, 1000 + i as i64))
            .collect();
        save_runs(&path, &runs);

        let back = load_runs(&path);
        assert_eq!(back.len(), MAX_RUNS_KEPT, "oldest dropped");
        // The newest survived, the oldest did not.
        assert_eq!(back.last().unwrap().started_at, runs.last().unwrap().started_at);
        assert!(back.first().unwrap().started_at > runs.first().unwrap().started_at);

        std::fs::write(&path, "{ not json").unwrap();
        assert!(load_runs(&path).is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn loading_an_absent_workflow_is_none() {
        let dir = std::env::temp_dir().join(format!("wf-load-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(".agents").join("workflows")).unwrap();
        std::fs::write(
            dir.join(".agents").join("workflows").join("review.md"),
            "# R\n- step\n",
        )
        .unwrap();

        assert_eq!(load(&dir, "review").unwrap().task_count(), 1);
        assert!(load(&dir, "nope").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
