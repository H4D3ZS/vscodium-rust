//! First-run readiness: is this install actually able to do a turn?
//!
//! Upstream's onboarding is an account-synced record of which tips a user has
//! seen, which is not useful here. What *is* useful is the thing that goes
//! wrong on a fresh local-inference setup, and those failure modes are already
//! known and documented:
//!
//! 1. **No server.** Nothing listening on the inference endpoint at all.
//! 2. **No model loaded.** The server answers but holds nothing.
//! 3. **Context too small.** A server started with the common
//!    `--ctx-size 4096` default fails on the *very first* agent turn, because
//!    the system prompt plus tool schemas alone are several thousand tokens.
//!    This is the single most common first-run failure and it presents as a
//!    confusing mid-turn error rather than as a setup problem.
//! 4. **A wedged backend.** Grammar-constrained tool calls have intermittently
//!    deadlocked `llama.cpp`; the signature is `is_busy: true` with a *frozen*
//!    `last_use` across repeated health checks. Plain generation keeps working,
//!    so it looks like the agent is broken rather than the backend.
//!
//! Each of those is detectable, and each has a specific remedy worth printing
//! instead of a generic "check your configuration". The judgement is pure —
//! facts in, findings out — so it is covered by tests rather than discovered on
//! someone's first run.

use serde::Serialize;

/// Context window below which an agent turn cannot succeed.
///
/// Not a guess: the system prompt plus the tool schemas are several thousand
/// tokens before the user has typed anything, and a turn needs room for the
/// transcript and the model's reply on top.
pub const MIN_USABLE_CONTEXT: usize = 32_768;

/// What a check found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Status {
    /// Ready.
    Ok,
    /// Works, but will bite later.
    Warn,
    /// An agent turn will fail.
    Fail,
}

/// One finding, with the remedy attached. A check that cannot say what to do
/// about itself is not worth showing.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Check {
    pub id: &'static str,
    pub title: String,
    pub status: Status,
    pub detail: String,
    /// Empty when there is nothing to do.
    pub remedy: String,
}

/// What a probe of the local setup found. Everything optional, because a probe
/// that could not reach the server knows nothing else.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    pub endpoint: String,
    /// `None` means the probe has not run yet, as opposed to "failed".
    pub server_reachable: Option<bool>,
    pub error: Option<String>,
    /// Model ids the server reports.
    pub models: Vec<String>,
    /// Context window of the selected model, as the server reports it.
    pub context_length: Option<usize>,
    /// From the health endpoint.
    pub is_busy: Option<bool>,
    /// `last_use` seen across two health checks. Equal values while busy is the
    /// wedge signature.
    pub last_use_unchanged_while_busy: bool,
    pub workspace_open: bool,
}

fn check(id: &'static str, title: &str, status: Status, detail: &str, remedy: &str) -> Check {
    Check {
        id,
        title: title.to_string(),
        status,
        detail: detail.to_string(),
        remedy: remedy.to_string(),
    }
}

/// Judge the facts. Ordered worst-first, because the first thing in the list
/// should be the thing to fix.
pub fn evaluate(f: &Facts) -> Vec<Check> {
    let mut out = Vec::new();
    let endpoint = if f.endpoint.is_empty() {
        "the inference endpoint"
    } else {
        &f.endpoint
    };

    match f.server_reachable {
        None => {
            out.push(check(
                "server",
                "Inference server",
                Status::Warn,
                "Not checked yet.",
                "Run the check.",
            ));
            // Nothing downstream is knowable yet; reporting it as broken would
            // be noise.
            return out;
        }
        Some(false) => {
            let detail = f
                .error
                .clone()
                .unwrap_or_else(|| format!("Nothing answered at {endpoint}."));
            out.push(check(
                "server",
                "Inference server",
                Status::Fail,
                &detail,
                "Start a local OpenAI-compatible server (Lemonade, llama-server, Ollama, \
                 LM Studio) and load a model with at least 32k context. The default endpoint \
                 is 127.0.0.1:13305.",
            ));
            return out;
        }
        Some(true) => out.push(check(
            "server",
            "Inference server",
            Status::Ok,
            &format!("Answering at {endpoint}."),
            "",
        )),
    }

    if f.models.is_empty() {
        out.push(check(
            "model",
            "Loaded model",
            Status::Fail,
            "The server is up but reports no models.",
            "Load a model — e.g. `lemonade-server pull <model>` then load it, or start \
             llama-server with a `--model` path.",
        ));
    } else {
        out.push(check(
            "model",
            "Loaded model",
            Status::Ok,
            &format!(
                "{} model(s): {}",
                f.models.len(),
                f.models
                    .iter()
                    .take(3)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            "",
        ));
    }

    match f.context_length {
        Some(n) if n < MIN_USABLE_CONTEXT => out.push(check(
            "context",
            "Context window",
            Status::Fail,
            &format!(
                "{n} tokens. The system prompt and tool schemas alone are several thousand, \
                 so the first agent turn will fail before you have typed anything."
            ),
            &format!(
                "Reload the model with at least {MIN_USABLE_CONTEXT} \
                 (`--ctx-size {MIN_USABLE_CONTEXT}` or higher). The common `--ctx-size 4096` \
                 default cannot run an agent turn."
            ),
        )),
        Some(n) => out.push(check(
            "context",
            "Context window",
            Status::Ok,
            &format!("{n} tokens."),
            "",
        )),
        None => out.push(check(
            "context",
            "Context window",
            Status::Warn,
            "The server did not report a context window.",
            "Check the server was started with an explicit context size; anything under \
             32k will fail on the first agent turn.",
        )),
    }

    // The wedge: busy with a frozen `last_use`. Only reported when both hold,
    // because "busy" on its own is just a turn in flight.
    if f.is_busy == Some(true) && f.last_use_unchanged_while_busy {
        out.push(check(
            "wedged",
            "Backend state",
            Status::Fail,
            "The backend reports busy with an unchanging `last_use` — the known \
             grammar-constrained tool-call deadlock. Plain generation keeps working, which \
             is why this looks like the agent is broken rather than the server.",
            "A soft reload (`POST /api/v1/load`) sometimes clears it; killing the server \
             process always does.",
        ));
    } else if f.is_busy == Some(true) {
        out.push(check(
            "wedged",
            "Backend state",
            Status::Ok,
            "Busy with a live request.",
            "",
        ));
    }

    if !f.workspace_open {
        out.push(check(
            "workspace",
            "Workspace",
            Status::Warn,
            "No folder is open, so file tools have nothing to act on.",
            "Open a project folder.",
        ));
    }

    // Worst first: the thing to fix should be at the top.
    out.sort_by_key(|c| match c.status {
        Status::Fail => 0,
        Status::Warn => 1,
        Status::Ok => 2,
    });
    out
}

/// Can an agent turn succeed right now?
pub fn ready(checks: &[Check]) -> bool {
    !checks.iter().any(|c| c.status == Status::Fail)
}

/// One-line summary for a status bar.
pub fn summary(checks: &[Check]) -> String {
    let fails = checks.iter().filter(|c| c.status == Status::Fail).count();
    let warns = checks.iter().filter(|c| c.status == Status::Warn).count();
    match (fails, warns) {
        (0, 0) => "Ready".to_string(),
        (0, w) => format!("Ready — {w} warning(s)"),
        (f, _) => format!("Not ready — {f} blocking issue(s)"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn healthy() -> Facts {
        Facts {
            endpoint: "127.0.0.1:13305".into(),
            server_reachable: Some(true),
            error: None,
            models: vec!["qwen3-32b".into()],
            context_length: Some(65_536),
            is_busy: Some(false),
            last_use_unchanged_while_busy: false,
            workspace_open: true,
        }
    }

    fn find<'a>(cs: &'a [Check], id: &str) -> Option<&'a Check> {
        cs.iter().find(|c| c.id == id)
    }

    #[test]
    fn a_healthy_setup_is_ready_with_nothing_to_do() {
        let cs = evaluate(&healthy());
        assert!(ready(&cs));
        assert!(cs.iter().all(|c| c.status == Status::Ok), "{cs:?}");
        assert!(cs.iter().all(|c| c.remedy.is_empty()));
        assert_eq!(summary(&cs), "Ready");
    }

    #[test]
    fn an_unreachable_server_stops_the_report_there() {
        // Nothing downstream is knowable, and listing "no model loaded" as a
        // second failure would send the user chasing two problems.
        let f = Facts {
            server_reachable: Some(false),
            error: Some("connection refused".into()),
            ..Facts::default()
        };
        let cs = evaluate(&f);
        assert_eq!(cs.len(), 1);
        assert_eq!(cs[0].id, "server");
        assert_eq!(cs[0].status, Status::Fail);
        assert!(cs[0].detail.contains("connection refused"));
        assert!(cs[0].remedy.contains("13305"));
        assert!(!ready(&cs));
    }

    #[test]
    fn an_unrun_probe_is_a_warning_not_a_failure() {
        let cs = evaluate(&Facts::default());
        assert_eq!(cs.len(), 1);
        assert_eq!(cs[0].status, Status::Warn);
        assert!(ready(&cs), "not yet checked is not the same as broken");
    }

    #[test]
    fn the_4096_context_default_is_caught_as_a_blocking_failure() {
        // The most common first-run failure: it presents as a confusing
        // mid-turn error rather than as a setup problem.
        let mut f = healthy();
        f.context_length = Some(4096);
        let cs = evaluate(&f);
        let c = find(&cs, "context").unwrap();
        assert_eq!(c.status, Status::Fail);
        assert!(c.detail.contains("4096"));
        assert!(c.remedy.contains("32768"), "{}", c.remedy);
        assert!(!ready(&cs));

        // Exactly at the floor is fine.
        f.context_length = Some(MIN_USABLE_CONTEXT);
        assert_eq!(find(&evaluate(&f), "context").unwrap().status, Status::Ok);
        // One token under is not.
        f.context_length = Some(MIN_USABLE_CONTEXT - 1);
        assert_eq!(find(&evaluate(&f), "context").unwrap().status, Status::Fail);
    }

    #[test]
    fn an_unreported_context_window_warns_rather_than_assuming() {
        let mut f = healthy();
        f.context_length = None;
        let c = find(&evaluate(&f), "context").unwrap().clone();
        assert_eq!(c.status, Status::Warn);
        assert!(ready(&evaluate(&f)), "unknown is not known-bad");
    }

    #[test]
    fn a_server_with_no_models_fails() {
        let mut f = healthy();
        f.models.clear();
        let cs = evaluate(&f);
        let c = find(&cs, "model").unwrap();
        assert_eq!(c.status, Status::Fail);
        assert!(c.remedy.contains("pull"));
        assert!(!ready(&cs));
    }

    #[test]
    fn the_wedge_is_only_reported_when_busy_and_frozen_together() {
        // Busy on its own is just a turn in flight; calling that a deadlock
        // would fire on every normal run.
        let mut f = healthy();
        f.is_busy = Some(true);
        f.last_use_unchanged_while_busy = false;
        let cs = evaluate(&f);
        assert_eq!(find(&cs, "wedged").unwrap().status, Status::Ok);
        assert!(ready(&cs));

        // Busy *and* frozen is the documented deadlock signature.
        f.last_use_unchanged_while_busy = true;
        let cs = evaluate(&f);
        let c = find(&cs, "wedged").unwrap();
        assert_eq!(c.status, Status::Fail);
        assert!(c.remedy.contains("killing the server"));
        assert!(!ready(&cs));

        // Not busy: not mentioned at all.
        f.is_busy = Some(false);
        assert!(find(&evaluate(&f), "wedged").is_none());
    }

    #[test]
    fn no_open_folder_warns_without_blocking() {
        let mut f = healthy();
        f.workspace_open = false;
        let cs = evaluate(&f);
        assert_eq!(find(&cs, "workspace").unwrap().status, Status::Warn);
        assert!(ready(&cs), "you can still hold a conversation");
        assert_eq!(summary(&cs), "Ready — 1 warning(s)");
    }

    #[test]
    fn findings_are_ordered_worst_first() {
        let mut f = healthy();
        f.context_length = Some(2048); // Fail
        f.workspace_open = false; // Warn
        let cs = evaluate(&f);
        let order: Vec<Status> = cs.iter().map(|c| c.status).collect();
        let mut sorted = order.clone();
        sorted.sort_by_key(|s| match s {
            Status::Fail => 0,
            Status::Warn => 1,
            Status::Ok => 2,
        });
        assert_eq!(order, sorted, "{cs:?}");
        assert_eq!(cs[0].status, Status::Fail);
        assert_eq!(summary(&cs), "Not ready — 1 blocking issue(s)");
    }

    #[test]
    fn every_problem_says_what_to_do_about_it() {
        // A check that cannot name a remedy is not worth showing.
        let mut f = healthy();
        f.models.clear();
        f.context_length = Some(1024);
        f.workspace_open = false;
        f.is_busy = Some(true);
        f.last_use_unchanged_while_busy = true;
        for c in evaluate(&f) {
            if c.status != Status::Ok {
                assert!(!c.remedy.is_empty(), "{} has no remedy", c.id);
            }
        }
    }
}
