//! The shell-facing switches of the run policy. Only the user's UI, settings
//! or `/yolo` command call these; no tool can reach them.
use super::sentient::Sentient;
use crate::domain::ai::run_policy::BudgetLimits;

impl Sentient {
    /// "Auto mode" (YOLO for the autonomous modes). Default on.
    pub fn auto_mode(&self) -> bool {
        self.tool_invoker.policy.auto_mode()
    }

    /// Turning it off also ends a run already in progress (its next tool call
    /// asks again); turning it on takes effect at the next run.
    pub fn set_auto_mode(&self, on: bool) {
        self.tool_invoker.policy.set_auto_mode(on);
        if !on {
            self.set_yolo_mode(false);
        }
    }

    /// `auto_mode_taint_guard` (default on).
    pub fn taint_guard(&self) -> bool {
        self.tool_invoker.policy.taint_guard()
    }

    pub fn set_taint_guard(&self, on: bool) {
        self.tool_invoker.policy.set_taint_guard(on);
    }

    pub fn budget_limits(&self) -> BudgetLimits {
        self.tool_invoker.policy.limits()
    }

    pub fn set_budget_limits(&self, limits: BudgetLimits) {
        self.tool_invoker.policy.set_limits(limits);
    }
}
