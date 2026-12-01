//! User-controlled run policy: auto mode, the taint guard and run budgets.
//!
//! Everything here is changed only through [`crate::domain::ai::engine`]'s
//! `set_*` methods, which the shell (UI / settings / the user's `/yolo`
//! command) calls. No tool, skill, retrieved text or ACP peer has a path to
//! them: the model can only produce tool calls, and none of those tools reads
//! or writes this struct.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::RwLock;

/// Per-run ceilings (OWASP LLM06). Alongside, not instead of, the iteration cap.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BudgetLimits {
    /// Estimated input + output tokens for one run.
    pub max_tokens: u64,
    /// Estimated spend for one run, USD (local providers cost 0).
    pub max_cost_usd: f64,
    /// Wall-clock seconds for one run.
    pub max_secs: u64,
    /// Subagents (`task`, `task_parallel` entries, `spawn_subagent`, ...) per run.
    pub max_subagents: usize,
}

impl Default for BudgetLimits {
    fn default() -> Self {
        Self {
            max_tokens: 4_000_000,
            max_cost_usd: 10.0,
            max_secs: 3 * 60 * 60,
            max_subagents: 24,
        }
    }
}

fn env_num<T: std::str::FromStr + PartialOrd + Default>(key: &str) -> Option<T> {
    std::env::var(key)
        .ok()?
        .trim()
        .parse::<T>()
        .ok()
        .filter(|n| *n > T::default())
}

impl BudgetLimits {
    /// Defaults, overridable with `KORTEX_RUN_MAX_TOKENS`, `KORTEX_RUN_MAX_COST_USD`,
    /// `KORTEX_RUN_MAX_SECS` and `KORTEX_MAX_SUBAGENTS` (positive numbers only).
    pub fn from_env() -> Self {
        let d = Self::default();
        Self {
            max_tokens: env_num("KORTEX_RUN_MAX_TOKENS").unwrap_or(d.max_tokens),
            max_cost_usd: env_num("KORTEX_RUN_MAX_COST_USD").unwrap_or(d.max_cost_usd),
            max_secs: env_num("KORTEX_RUN_MAX_SECS").unwrap_or(d.max_secs),
            max_subagents: env_num("KORTEX_MAX_SUBAGENTS").unwrap_or(d.max_subagents),
        }
    }
}

pub struct RunPolicy {
    /// The user's "Auto mode" switch. On: autonomous modes run with YOLO.
    auto_mode: AtomicBool,
    /// `auto_mode_taint_guard`: Dangerous tools ask once after untrusted input.
    taint_guard: AtomicBool,
    limits: RwLock<BudgetLimits>,
    subagents_this_run: AtomicUsize,
}

impl Default for RunPolicy {
    fn default() -> Self {
        Self {
            auto_mode: AtomicBool::new(true),
            taint_guard: AtomicBool::new(crate::domain::ai::env_flag::on(
                "KORTEX_AUTO_TAINT_GUARD",
                true,
            )),
            limits: RwLock::new(BudgetLimits::from_env()),
            subagents_this_run: AtomicUsize::new(0),
        }
    }
}

impl RunPolicy {
    pub fn auto_mode(&self) -> bool {
        self.auto_mode.load(Ordering::SeqCst)
    }
    pub fn set_auto_mode(&self, on: bool) {
        self.auto_mode.store(on, Ordering::SeqCst);
    }
    pub fn taint_guard(&self) -> bool {
        self.taint_guard.load(Ordering::SeqCst)
    }
    pub fn set_taint_guard(&self, on: bool) {
        self.taint_guard.store(on, Ordering::SeqCst);
    }
    pub fn limits(&self) -> BudgetLimits {
        *self.limits.read().unwrap_or_else(|e| e.into_inner())
    }
    pub fn set_limits(&self, limits: BudgetLimits) {
        *self.limits.write().unwrap_or_else(|e| e.into_inner()) = limits;
    }
    /// A new top-level run starts: its subagent allowance is fresh.
    pub fn reset_run(&self) {
        self.subagents_this_run.store(0, Ordering::SeqCst);
    }
    /// Reserve `n` subagents for the current run, or say why not.
    pub fn charge_subagents(&self, n: usize) -> Result<(), String> {
        let max = self.limits().max_subagents;
        let used = self.subagents_this_run.fetch_add(n, Ordering::SeqCst);
        if used + n > max {
            self.subagents_this_run.fetch_sub(n, Ordering::SeqCst);
            return Err(format!(
                "Subagent budget exhausted: {used} of {max} already used this run (KORTEX_MAX_SUBAGENTS)."
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_mode_defaults_on_and_subagents_are_capped() {
        let p = RunPolicy::default();
        assert!(p.auto_mode() && p.taint_guard());
        p.set_limits(BudgetLimits {
            max_subagents: 3,
            ..BudgetLimits::default()
        });
        assert!(p.charge_subagents(2).is_ok());
        assert!(
            p.charge_subagents(2).is_err(),
            "fan-out past the cap must be refused"
        );
        assert!(p.charge_subagents(1).is_ok());
        p.reset_run();
        assert!(p.charge_subagents(3).is_ok());
    }
}
