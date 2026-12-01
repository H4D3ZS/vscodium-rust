//! Round driver for injection rules: the engine (or a test) supplies the network.

use super::{Finding, InjectionRule, Probe, Session};
use crate::vega::model::{HttpRequest, HttpResponse, PathState};

/// Upper bound on requests one rule may cause per path.
pub const MAX_FETCHES: usize = 96;
/// Upper bound on submit/answer rounds per rule.
pub const MAX_ROUNDS: usize = 64;

pub struct Driver<'a> {
    rule: &'a dyn InjectionRule,
    pub session: Session,
    queue: Vec<Probe>,
    fetched: usize,
}

/// What a finished run produced.
pub struct Outcome {
    pub findings: Vec<Finding>,
    /// Saved-response indices whose pair should also go through the passive rules.
    pub checks: Vec<u32>,
    pub sent: Vec<HttpRequest>,
    pub saved: Vec<(u32, HttpRequest, HttpResponse)>,
}

impl<'a> Driver<'a> {
    pub fn new(rule: &'a dyn InjectionRule, ps: &PathState, baseline: HttpResponse) -> Self {
        let mut session = Session::new(ps, baseline);
        let queue = rule.start(&mut session);
        Self {
            rule,
            session,
            queue,
            fetched: 0,
        }
    }

    /// Probes not yet sent (same slot never goes out twice), capped by `MAX_FETCHES`.
    pub fn next_batch(&mut self) -> Vec<Probe> {
        let mut out: Vec<Probe> = Vec::new();
        for p in std::mem::take(&mut self.queue) {
            let dup = self.session.has_saved(p.index) || out.iter().any(|o| o.index == p.index);
            if dup || self.fetched + out.len() >= MAX_FETCHES {
                continue;
            }
            out.push(p);
        }
        self.fetched += out.len();
        out
    }

    /// Hand back the answers for a batch; the rule may queue follow-up probes.
    pub fn deliver(&mut self, answered: Vec<(Probe, HttpResponse)>) {
        let indices: Vec<u32> = answered.iter().map(|(p, _)| p.index).collect();
        for (p, res) in answered {
            self.session.store(p.index, p.req, res);
        }
        for idx in indices {
            let more = self.rule.on_response(&mut self.session, idx);
            self.queue.extend(more);
        }
    }

    pub fn finish(self) -> Outcome {
        let saved = self
            .session
            .saved()
            .iter()
            .map(|(i, s)| (*i, s.req.clone(), s.res.clone()))
            .collect();
        Outcome {
            findings: self.session.findings,
            checks: self.session.checks,
            sent: Vec::new(),
            saved,
        }
    }
}

/// Synchronous run against a closure standing in for the network.
pub fn run_with(
    rule: &dyn InjectionRule,
    ps: &PathState,
    baseline: HttpResponse,
    mut fetch: impl FnMut(&HttpRequest) -> HttpResponse,
) -> Outcome {
    let mut d = Driver::new(rule, ps, baseline);
    let mut sent = Vec::new();
    for _ in 0..MAX_ROUNDS {
        let batch = d.next_batch();
        if batch.is_empty() {
            break;
        }
        let answered = batch
            .into_iter()
            .map(|p| {
                sent.push(p.req.clone());
                let r = fetch(&p.req);
                (p, r)
            })
            .collect();
        d.deliver(answered);
    }
    let mut out = d.finish();
    out.sent = sent;
    out
}
