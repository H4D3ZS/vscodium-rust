//! Craft API tests: a fake probe (no browser, no network), a fake agent backend, and a tiny
//! static website fixture written to a temp dir.

use super::*;
use crate::domain::acp::{AcpEvent, AgentBackend, PermissionOption, PermissionPrompt, StopKind};
use async_trait::async_trait;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex as StdMutex;

const ORIGINAL: &str = "<html><body><h1>Acme Bakery</h1><nav>Home Menu Contact</nav><p>Fresh bread daily</p></body></html>";
const WRONG: &str = "<html><body><p>coming soon</p></body></html>";

/// The "target": a tiny static site on disk, stood in for by a URL that never leaves the process.
fn fixture() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("index.html"), ORIGINAL).unwrap();
    dir
}

/// "Photographs" a page by writing its HTML as the picture; similarity is word overlap.
struct FakeProbe {
    original: std::path::PathBuf,
}

impl SiteProbe for FakeProbe {
    fn capture(&self, source: &Source, out: &Path, widths: &[u32]) -> Result<(), String> {
        let dir = match source {
            Source::Url(_) => self.original.clone(),
            Source::Dir(d) => d.clone(),
        };
        let html = std::fs::read_to_string(dir.join("index.html")).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
        for w in widths {
            std::fs::write(out.join(format!("screenshot-{w}.png")), &html)
                .map_err(|e| e.to_string())?;
        }
        std::fs::write(out.join("README.md"), "blueprint").map_err(|e| e.to_string())
    }

    fn similarity(&self, a: &Path, b: &Path) -> Result<f64, String> {
        let words = |p: &Path| -> Result<std::collections::HashSet<String>, String> {
            let t = std::fs::read_to_string(p).map_err(|e| e.to_string())?;
            Ok(t.split(|c: char| !c.is_alphanumeric())
                .filter(|w| !w.is_empty())
                .map(String::from)
                .collect())
        };
        let (x, y) = (words(a)?, words(b)?);
        Ok(100.0 * x.intersection(&y).count() as f64 / x.union(&y).count().max(1) as f64)
    }
}

/// An agent that writes a wrong page first, then the right one, and asks permission once.
#[derive(Default)]
struct FakeAgent {
    root: StdMutex<std::path::PathBuf>,
    turns: AtomicUsize,
    resolved: StdMutex<Vec<(u64, Option<String>)>>,
    answered: tokio::sync::Notify,
}

#[async_trait]
impl AgentBackend for FakeAgent {
    fn name(&self) -> String {
        "fake".into()
    }

    async fn prompt(
        &self,
        text: String,
        sink: crate::domain::acp::EventSink,
    ) -> Result<StopKind, String> {
        let turn = self.turns.fetch_add(1, Ordering::SeqCst);
        let root = self.root.lock().unwrap().clone();
        if turn == 0 {
            assert!(
                text.contains("Clean room"),
                "first prompt carries the clean-room brief"
            );
            let opt = PermissionOption {
                id: "allow".into(),
                name: "Allow".into(),
                allow: true,
            };
            let _ = sink.send(AcpEvent::Permission(PermissionPrompt {
                id: 7,
                title: "run npm".into(),
                options: vec![opt],
            }));
            self.answered.notified().await; // the turn blocks until the user answers
        } else {
            assert!(
                text.contains("alike"),
                "later prompts carry the measured differences"
            );
        }
        std::fs::create_dir_all(root.join("site")).map_err(|e| e.to_string())?;
        std::fs::write(
            root.join("site/index.html"),
            if turn == 0 { WRONG } else { ORIGINAL },
        )
        .map_err(|e| e.to_string())?;
        let _ = sink.send(AcpEvent::Text(format!("wrote page {turn}")));
        Ok(StopKind::EndTurn)
    }

    async fn cancel(&self) {}

    fn resolve_permission(&self, id: u64, option: Option<String>) {
        self.resolved.lock().unwrap().push((id, option));
        self.answered.notify_one();
    }
}

struct FakeAgents(std::sync::Arc<FakeAgent>);

#[async_trait]
impl AgentFactory for FakeAgents {
    fn choices(&self) -> Vec<AgentChoice> {
        vec![AgentChoice::Builtin, AgentChoice::Acp("fake".into())]
    }

    async fn open(
        &self,
        _: &AgentChoice,
        root: &Path,
    ) -> Result<std::sync::Arc<dyn AgentBackend>, String> {
        *self.0.root.lock().unwrap() = root.to_path_buf();
        Ok(self.0.clone())
    }
}

fn setup() -> (
    tempfile::TempDir,
    tempfile::TempDir,
    Craft,
    std::sync::Arc<FakeAgent>,
) {
    let (ws, site) = (tempfile::tempdir().unwrap(), fixture());
    let agent = std::sync::Arc::new(FakeAgent::default());
    let probe = std::sync::Arc::new(FakeProbe {
        original: site.path().to_path_buf(),
    });
    let craft = Craft::new(
        ws.path().to_path_buf(),
        probe,
        std::sync::Arc::new(FakeAgents(agent.clone())),
    );
    (ws, site, craft, agent)
}

fn target() -> Target {
    Target::Website("https://bakery.example.com/".into())
}

#[tokio::test]
async fn study_writes_reference_pictures_inside_the_workspace() {
    let (ws, _site, craft, _) = setup();
    let report = craft.study(target()).await.unwrap();
    assert!(report
        .reference_dir
        .starts_with(ws.path().join("craft-out")));
    assert_eq!(report.widths, [1440, 768, 390]);
    assert!(report.files.contains(&"screenshot-390.png".to_string()));
    let s = craft.status();
    assert_eq!((s.step, s.running), (Step::Build, false));
}

#[tokio::test]
async fn study_refuses_private_and_non_http_targets() {
    let (_ws, _site, craft, _) = setup();
    for bad in [
        "http://127.0.0.1:8080/",
        "file:///etc/hosts",
        "http://localhost/",
    ] {
        assert!(
            craft.study(Target::Website(bad.into())).await.is_err(),
            "{bad}"
        );
    }
}

#[tokio::test]
async fn build_needs_a_study_first() {
    let (_ws, _site, craft, _) = setup();
    let plan = craft.plan_for(target(), "").unwrap();
    assert!(craft.start_build(plan, AgentChoice::Builtin).await.is_err());
}

#[tokio::test]
async fn build_refines_until_alike_and_forwards_permissions() {
    let (ws, _site, craft, agent) = setup();
    craft.study(target()).await.unwrap();
    let plan = craft.plan_for(target(), "my own bakery page").unwrap();
    let job = craft
        .start_build(plan, AgentChoice::Acp("fake".into()))
        .await
        .unwrap();

    // The prompt reaches the status while the turn is blocked; the user's answer reaches the agent.
    while craft.status().permissions.is_empty() {
        tokio::task::yield_now().await;
    }
    craft.resolve_permission(7, Some("allow".into()));
    assert!(craft.status().permissions.is_empty());
    let result = job.wait().await.unwrap();
    assert_eq!(
        agent.resolved.lock().unwrap().as_slice(),
        [(7, Some("allow".to_string()))]
    );

    assert_eq!(
        agent.turns.load(Ordering::SeqCst),
        2,
        "one refinement round fixed it"
    );
    assert!(result.site_dir.starts_with(ws.path().join("craft-out")));
    let s = craft.status();
    assert_eq!(s.step, Step::Ready);
    assert_eq!(s.checks.len(), 2);
    assert!(
        !s.checks[0].passed && s.checks[0].overall < 90.0,
        "wrong page first: {:?}",
        s.checks[0]
    );
    assert!(
        s.checks[1].passed && s.checks[1].scores.len() == 3,
        "{:?}",
        s.checks[1]
    );
    assert!(s.log.iter().any(|l| l.contains("wrote page 1")));
}

#[tokio::test]
async fn check_reports_a_missing_site() {
    let (_ws, _site, craft, _) = setup();
    craft.study(target()).await.unwrap();
    let plan = craft.plan().unwrap();
    let built = BuildResult {
        site_dir: plan.output_dir.join("site"),
        rounds: 0,
        agent: String::new(),
    };
    let r = craft.check(&built).await.unwrap();
    assert!(!r.passed && r.notes[0].contains("site/index.html"));
    assert!(
        craft.mark_ready().is_ok(),
        "a check ran, so the user may still accept"
    );
}

#[test]
fn tool_set_is_small_and_compact() {
    let defs = tools::definitions();
    assert_eq!(defs.len(), 5);
    assert_eq!(
        defs.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(),
        tools::NAMES
    );
    let bytes = serde_json::to_string(&defs).unwrap().len();
    assert!(
        bytes < 3000,
        "schemas stay small for local models: {bytes} bytes"
    );
}

#[tokio::test]
async fn status_tool_works_on_a_fresh_workspace() {
    let ws = tempfile::tempdir().unwrap();
    let v = tools::handle(ws.path(), "craft_status", serde_json::json!({}))
        .await
        .unwrap();
    assert_eq!(v["step"], "Study");
    assert!(
        tools::handle(ws.path(), "craft_build", serde_json::json!({}))
            .await
            .is_err(),
        "build before study"
    );
}
