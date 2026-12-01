//! [`Craft`]: the small API (`study`, `start_build`, `check`, `status`) over the probe and the
//! chosen coding agent. One run per workspace at a time; clones share the same state.

use super::agent::{AgentChoice, AgentFactory};
use super::brief::{self, REFERENCE_DIR, SITE_DIR};
use super::probe::{SiteProbe, Source};
use super::safety::{output_dir, validate_target};
use super::types::{BuildResult, CheckReport, Plan, Status, Step, StudyReport, Target};
use crate::domain::acp::{AcpEvent, AgentBackend};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

/// Widths a website is studied and compared at (desktop, tablet, phone).
pub const DEFAULT_WIDTHS: [u32; 3] = [1440, 768, 390];
const LOG_LINES: usize = 40;

#[derive(Default)]
struct Inner {
    status: Status,
    plan: Option<Plan>,
    backend: Option<Arc<dyn AgentBackend>>,
}

#[derive(Clone)]
pub struct Craft {
    workspace: PathBuf,
    probe: Arc<dyn SiteProbe>,
    agents: Arc<dyn AgentFactory>,
    inner: Arc<Mutex<Inner>>,
}

/// A running build; `wait` returns once the agent has finished and the last check ran.
pub struct BuildJob(tokio::task::JoinHandle<Result<BuildResult, String>>);

impl BuildJob {
    pub async fn wait(self) -> Result<BuildResult, String> {
        self.0
            .await
            .map_err(|e| format!("build task failed: {e}"))?
    }
}

impl Craft {
    pub fn new(
        workspace: PathBuf,
        probe: Arc<dyn SiteProbe>,
        agents: Arc<dyn AgentFactory>,
    ) -> Self {
        Self {
            workspace,
            probe,
            agents,
            inner: Default::default(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn status(&self) -> Status {
        self.lock().status.clone()
    }

    pub fn agent_choices(&self) -> Vec<AgentChoice> {
        self.agents.choices()
    }

    /// The plan of the current study or build, if any.
    pub fn plan(&self) -> Option<Plan> {
        self.lock().plan.clone()
    }

    /// Marks the last build ready (what `craft_ready` does); it needs a passing or final check.
    pub fn mark_ready(&self) -> Result<BuildResult, String> {
        let mut g = self.lock();
        let plan = g.plan.clone().ok_or("nothing studied yet")?;
        let last = g.status.checks.last().ok_or("run craft_check first")?;
        let msg = format!("Ready: {:.0}% alike.", last.overall);
        let result = BuildResult {
            site_dir: plan.output_dir.join(SITE_DIR),
            rounds: g.status.round,
            agent: g.status.agent.clone().unwrap_or_default(),
        };
        g.status.step = Step::Ready;
        g.status.message = msg;
        g.status.build = Some(result.clone());
        Ok(result)
    }

    /// A plan for `target` with the output folder inside the workspace.
    pub fn plan_for(&self, target: Target, goal: &str) -> Result<Plan, String> {
        let target = validate_target(target.label())?;
        let output_dir = output_dir(&self.workspace, &target)?;
        Ok(Plan {
            target,
            goal: goal.into(),
            output_dir,
            widths: DEFAULT_WIDTHS.to_vec(),
            max_rounds: 3,
            good_enough: 90.0,
        })
    }

    /// Shows why a request was refused without touching a run that is in progress.
    fn refuse(&self, what: &str, why: String) -> String {
        self.lock().status.message = format!("{what} refused: {why}");
        why
    }

    fn set(&self, step: Step, running: bool, message: impl Into<String>) {
        let mut g = self.lock();
        g.status.step = step;
        g.status.running = running;
        g.status.message = message.into();
    }

    /// Study: photograph the original at each width into `<output>/reference/`.
    pub async fn study(&self, target: Target) -> Result<StudyReport, String> {
        let plan = self
            .plan_for(target, "")
            .map_err(|e| self.refuse("Study", e))?;
        if self.lock().status.running {
            return Err(self.refuse("Study", "a craft run is already in progress".into()));
        }
        {
            let mut g = self.lock();
            g.status = Status {
                target: Some(plan.target.label().into()),
                ..Status::default()
            };
            g.plan = Some(plan.clone());
        }
        self.set(Step::Study, true, "Photographing the page at each width...");
        let reference = plan.output_dir.join(REFERENCE_DIR);
        if reference.exists() {
            std::fs::remove_dir_all(&reference).map_err(|e| e.to_string())?;
        }
        std::fs::create_dir_all(&plan.output_dir)
            .map_err(|e| format!("{}: {e}", plan.output_dir.display()))?;
        let (probe, widths, Target::Website(url)) =
            (self.probe.clone(), plan.widths.clone(), plan.target.clone());
        let out = reference.clone();
        let w = widths.clone();
        let done =
            tokio::task::spawn_blocking(move || probe.capture(&Source::Url(url), &out, &w)).await;
        let result = done.map_err(|e| e.to_string()).and_then(|r| r);
        if let Err(e) = result {
            self.set(Step::Study, false, format!("Study failed: {e}"));
            return Err(e);
        }
        let mut files: Vec<String> = std::fs::read_dir(&reference)
            .map(|d| {
                d.flatten()
                    .filter_map(|e| e.file_name().into_string().ok())
                    .collect()
            })
            .unwrap_or_default();
        files.sort();
        let report = StudyReport {
            reference_dir: reference,
            widths,
            files,
        };
        self.lock().status.study = Some(report.clone());
        self.set(
            Step::Build,
            false,
            "Study done. Pick a builder agent and start the build.",
        );
        Ok(report)
    }

    /// Build: the chosen agent writes `<output>/site/`, then the check runs and the agent
    /// refines until it is alike enough or the rounds run out.
    pub async fn start_build(&self, plan: Plan, agent: AgentChoice) -> Result<BuildJob, String> {
        let studied = plan.output_dir.join(REFERENCE_DIR).join(format!(
            "screenshot-{}.png",
            plan.widths.first().copied().unwrap_or(0)
        ));
        if !studied.is_file() {
            return Err(self.refuse(
                "Build",
                "study the target first: no reference pictures found".into(),
            ));
        }
        super::safety::ensure_inside(&self.workspace, &plan.output_dir)
            .map_err(|e| self.refuse("Build", e))?;
        {
            let mut g = self.lock();
            if g.status.running {
                drop(g);
                return Err(self.refuse("Build", "a craft run is already in progress".into()));
            }
            g.status.running = true;
            g.status.agent = Some(agent.label());
            g.plan = Some(plan.clone());
        }
        let backend = match self.agents.open(&agent, &plan.output_dir).await {
            Ok(b) => b,
            Err(e) => {
                self.set(
                    Step::Build,
                    false,
                    format!("Could not start {}: {e}", agent.label()),
                );
                return Err(e);
            }
        };
        self.lock().backend = Some(backend.clone());
        let me = self.clone();
        Ok(BuildJob(tokio::spawn(async move {
            let r = me.drive(&plan, backend, agent.label()).await;
            let mut g = me.lock();
            g.backend = None;
            g.status.running = false;
            if let Err(e) = &r {
                g.status.message = format!("Build stopped: {e}");
            }
            r
        })))
    }

    async fn drive(
        &self,
        plan: &Plan,
        backend: Arc<dyn AgentBackend>,
        agent: String,
    ) -> Result<BuildResult, String> {
        let mut prompt = brief::first_build(plan);
        for round in 0..=plan.max_rounds {
            self.set(
                Step::Build,
                true,
                format!("{agent} is building (round {})...", round + 1),
            );
            self.lock().status.round = round + 1;
            self.turn(&backend, prompt).await?;
            let report = self.run_check(plan).await?;
            prompt = brief::refine(&report);
            if report.passed || round == plan.max_rounds {
                break;
            }
        }
        self.set(
            Step::Ready,
            false,
            "Ready: review the result and the comparison.",
        );
        let rounds = self.lock().status.round;
        let result = BuildResult {
            site_dir: plan.output_dir.join(SITE_DIR),
            rounds,
            agent,
        };
        self.lock().status.build = Some(result.clone());
        Ok(result)
    }

    /// One agent turn, with its events folded into the status.
    async fn turn(&self, backend: &Arc<dyn AgentBackend>, text: String) -> Result<(), String> {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let b = backend.clone();
        let task = tokio::spawn(async move { b.prompt(text, tx).await });
        while let Some(ev) = rx.recv().await {
            self.note(ev);
        }
        task.await.map_err(|e| e.to_string())?.map(|_| ())
    }

    fn note(&self, ev: AcpEvent) {
        let mut g = self.lock();
        let line = match ev {
            AcpEvent::Text(t) => match g.status.log.last_mut() {
                Some(last) if last.starts_with("agent: ") && last.len() < 400 => {
                    last.push_str(&t);
                    return;
                }
                _ => format!("agent: {t}"),
            },
            AcpEvent::Tool(t) => format!("tool {} [{}]", t.title, t.status),
            AcpEvent::Notice(n) => n,
            AcpEvent::Error(e) => format!("error: {e}"),
            AcpEvent::Permission(p) => {
                g.status.permissions.push(p);
                return;
            }
            _ => return,
        };
        g.status.log.push(line);
        if g.status.log.len() > LOG_LINES {
            g.status.log.remove(0);
        }
    }

    async fn run_check(&self, plan: &Plan) -> Result<CheckReport, String> {
        self.set(
            Step::Check,
            true,
            "Comparing the build with the original...",
        );
        let round = self.lock().status.checks.len() as u32 + 1;
        let (probe, p) = (self.probe.clone(), plan.clone());
        let report =
            tokio::task::spawn_blocking(move || super::check::run_round(probe.as_ref(), &p, round))
                .await
                .map_err(|e| e.to_string())??;
        self.lock().status.checks.push(report.clone());
        Ok(report)
    }

    /// Check the last build again (also what `craft_check` runs).
    pub async fn check(&self, result: &BuildResult) -> Result<CheckReport, String> {
        let plan = self.lock().plan.clone().ok_or("nothing studied yet")?;
        if plan.output_dir.join(SITE_DIR) != result.site_dir {
            return Err("that build does not belong to the current plan".into());
        }
        let report = self.run_check(&plan).await?;
        self.set(
            if report.passed {
                Step::Ready
            } else {
                Step::Build
            },
            false,
            format!("Check: {:.0}% alike.", report.overall),
        );
        Ok(report)
    }

    /// Checks the build the plan points at (what the panel and `craft_check` run).
    pub async fn check_latest(&self) -> Result<CheckReport, String> {
        let plan = self.plan().ok_or("nothing studied yet")?;
        let (rounds, agent) = {
            let g = self.lock();
            (g.status.round, g.status.agent.clone().unwrap_or_default())
        };
        self.check(&BuildResult {
            site_dir: plan.output_dir.join(SITE_DIR),
            rounds,
            agent,
        })
        .await
    }

    /// Answers a permission prompt the builder raised (`None` denies).
    pub fn resolve_permission(&self, id: u64, option: Option<String>) {
        let backend = {
            let mut g = self.lock();
            g.status.permissions.retain(|p| p.id != id);
            g.backend.clone()
        };
        if let Some(b) = backend {
            b.resolve_permission(id, option);
        }
    }

    pub async fn cancel(&self) {
        let backend = self.lock().backend.clone();
        if let Some(b) = backend {
            b.cancel().await;
        }
        self.lock().status.permissions.clear();
    }
}
