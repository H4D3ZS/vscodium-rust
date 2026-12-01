//! Per-run token, cost and wall-clock budget (OWASP LLM06), checked every
//! iteration next to the iteration cap. Auto mode does not lift it.
use crate::domain::ai::run_policy::BudgetLimits;
use std::time::Instant;

/// Rough USD per million tokens (input, output) for a paid provider. Local
/// providers cost nothing. Deliberately pessimistic: this is a brake, not a bill.
const PAID_RATE_PER_MTOK: (f64, f64) = (3.0, 15.0);

pub struct RunBudget {
    limits: BudgetLimits,
    started: Instant,
    tokens_in: u64,
    tokens_out: u64,
    rate: (f64, f64),
}

impl Default for RunBudget {
    fn default() -> Self {
        Self::new(BudgetLimits::default(), false)
    }
}

impl RunBudget {
    pub fn new(limits: BudgetLimits, is_local: bool) -> Self {
        let rate = if is_local {
            (0.0, 0.0)
        } else {
            PAID_RATE_PER_MTOK
        };
        Self {
            limits,
            started: Instant::now(),
            tokens_in: 0,
            tokens_out: 0,
            rate,
        }
    }

    /// ~4 bytes per token, the same estimate the stream stats use.
    pub fn charge_request(&mut self, payload_bytes: usize) {
        self.tokens_in += (payload_bytes / 4) as u64;
    }

    pub fn charge_response(&mut self, text_bytes: usize) {
        self.tokens_out += (text_bytes / 4) as u64;
    }

    pub fn tokens(&self) -> u64 {
        self.tokens_in + self.tokens_out
    }

    pub fn cost_usd(&self) -> f64 {
        (self.tokens_in as f64 * self.rate.0 + self.tokens_out as f64 * self.rate.1) / 1_000_000.0
    }

    /// Which ceiling has been hit, if any.
    pub fn exceeded(&self) -> Option<String> {
        let secs = self.started.elapsed().as_secs();
        if self.tokens() > self.limits.max_tokens {
            Some(format!(
                "token budget ({} of {} est. tokens)",
                self.tokens(),
                self.limits.max_tokens
            ))
        } else if self.cost_usd() > self.limits.max_cost_usd {
            Some(format!(
                "cost budget (est. ${:.2} of ${:.2})",
                self.cost_usd(),
                self.limits.max_cost_usd
            ))
        } else if secs > self.limits.max_secs {
            Some(format!(
                "wall-clock budget ({secs}s of {}s)",
                self.limits.max_secs
            ))
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limits() -> BudgetLimits {
        BudgetLimits {
            max_tokens: 1000,
            max_cost_usd: 0.01,
            max_secs: 60,
            max_subagents: 4,
        }
    }

    #[test]
    fn token_ceiling_trips() {
        let mut b = RunBudget::new(limits(), true);
        b.charge_request(2000);
        assert!(b.exceeded().is_none());
        b.charge_response(4000);
        assert!(b.exceeded().unwrap().contains("token"));
    }

    #[test]
    fn cost_ceiling_trips_for_paid_but_not_local() {
        let mut paid = RunBudget::new(
            BudgetLimits {
                max_tokens: u64::MAX,
                ..limits()
            },
            false,
        );
        paid.charge_response(40_000);
        assert!(paid.exceeded().unwrap().contains("cost"));
        let mut local = RunBudget::new(
            BudgetLimits {
                max_tokens: u64::MAX,
                ..limits()
            },
            true,
        );
        local.charge_response(40_000);
        assert!(local.exceeded().is_none());
    }

    #[test]
    fn wall_clock_ceiling_trips() {
        let mut b = RunBudget::new(
            BudgetLimits {
                max_secs: 0,
                ..limits()
            },
            true,
        );
        b.started -= std::time::Duration::from_secs(2);
        assert!(b.exceeded().unwrap().contains("wall-clock"));
    }
}
