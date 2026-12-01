//! Per-target rate limits and a per-harness circuit breaker. Both take the
//! current time as an argument so tests need no sleeping.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

const WINDOW: Duration = Duration::from_secs(60);
const MAX_TRACKED_TARGETS: usize = 1024;
pub const DEFAULT_BREAKER_THRESHOLD: u32 = 5;
/// An open breaker lets one trial call through after this long.
pub const BREAKER_COOLDOWN: Duration = Duration::from_secs(300);

/// Sliding one-minute window of calls per target.
#[derive(Default)]
pub struct RateLimiter {
    hits: HashMap<String, VecDeque<Instant>>,
}

impl RateLimiter {
    /// Counts a call to `target` unless it would exceed `per_minute`.
    pub fn check(&mut self, target: &str, per_minute: u32, now: Instant) -> Result<(), String> {
        if self.hits.len() >= MAX_TRACKED_TARGETS {
            self.hits
                .retain(|_, q| q.back().is_some_and(|t| now.duration_since(*t) < WINDOW));
        }
        let queue = self.hits.entry(target.to_ascii_lowercase()).or_default();
        while queue
            .front()
            .is_some_and(|t| now.duration_since(*t) >= WINDOW)
        {
            queue.pop_front();
        }
        if queue.len() as u32 >= per_minute.max(1) {
            return Err(format!(
                "rate limit: '{target}' already got {per_minute} calls in the last minute"
            ));
        }
        queue.push_back(now);
        Ok(())
    }
}

#[derive(Default)]
struct Breaker {
    consecutive: u32,
    opened: Option<Instant>,
}

/// Stops a harness that keeps failing, so a broken or blocked run cannot
/// hammer a target.
#[derive(Default)]
pub struct Breakers {
    by_harness: HashMap<String, Breaker>,
}

impl Breakers {
    pub fn check(&mut self, harness: &str, now: Instant) -> Result<(), String> {
        let Some(b) = self.by_harness.get_mut(harness) else {
            return Ok(());
        };
        match b.opened {
            Some(at) if now.duration_since(at) < BREAKER_COOLDOWN => Err(format!(
                "circuit breaker open for '{harness}' after repeated failures; \
                 the operator can reset it in the Hunting panel"
            )),
            Some(_) => {
                // Half-open: one trial call; a single failure re-opens it.
                b.opened = None;
                b.consecutive = b.consecutive.saturating_sub(1);
                Ok(())
            }
            None => Ok(()),
        }
    }

    pub fn record(&mut self, harness: &str, ok: bool, threshold: u32, now: Instant) {
        let b = self.by_harness.entry(harness.to_string()).or_default();
        if ok {
            *b = Breaker::default();
            return;
        }
        b.consecutive += 1;
        if b.consecutive >= threshold.max(1) {
            b.opened = Some(now);
        }
    }

    pub fn reset(&mut self, harness: &str) {
        self.by_harness.remove(harness);
    }

    pub fn is_open(&self, harness: &str, now: Instant) -> bool {
        self.by_harness
            .get(harness)
            .and_then(|b| b.opened)
            .is_some_and(|at| now.duration_since(at) < BREAKER_COOLDOWN)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rate_limit_is_per_target_and_slides() {
        let (mut rl, t0) = (RateLimiter::default(), Instant::now());
        assert!(rl.check("a.example.com", 2, t0).is_ok());
        assert!(rl.check("A.example.com", 2, t0).is_ok());
        assert!(rl
            .check("a.example.com", 2, t0)
            .unwrap_err()
            .contains("rate limit"));
        assert!(
            rl.check("b.example.com", 2, t0).is_ok(),
            "other targets are independent"
        );
        assert!(
            rl.check("a.example.com", 2, t0 + WINDOW).is_ok(),
            "the window slid"
        );
    }

    #[test]
    fn breaker_opens_after_n_failures_and_half_opens() {
        let (mut br, t0) = (Breakers::default(), Instant::now());
        for _ in 0..2 {
            br.record("h", false, 3, t0);
            assert!(br.check("h", t0).is_ok());
        }
        br.record("h", false, 3, t0);
        assert!(br.check("h", t0).unwrap_err().contains("circuit breaker"));
        assert!(br.check("other", t0).is_ok());
        let later = t0 + BREAKER_COOLDOWN;
        assert!(
            br.check("h", later).is_ok(),
            "trial call after the cooldown"
        );
        br.record("h", false, 3, later);
        assert!(br.is_open("h", later), "one more failure re-opens it");
        br.reset("h");
        assert!(br.check("h", later).is_ok());
    }

    #[test]
    fn success_clears_the_failure_streak() {
        let (mut br, t0) = (Breakers::default(), Instant::now());
        br.record("h", false, 2, t0);
        br.record("h", true, 2, t0);
        br.record("h", false, 2, t0);
        assert!(br.check("h", t0).is_ok());
    }
}
