//! The autonomous agent loop (tool-use orchestration). The work lives in the
//! phase modules under `agent_loop/`; this file only sequences them.
use super::agent_loop::{early, step, LoopState};
pub use super::domain_tools::*;
pub use super::guards::*;
pub use super::subagent::*;
use super::sentient::Sentient;
use super::types::*;
use anyhow::Result;
use std::sync::Arc;

impl Sentient {
    /// Final anti-hallucination pass on an agent-loop answer: ground file/symbol
    /// references against the real workspace and, when configured, qualify or
    /// withhold a low-confidence ungrounded claim. Defaults ON for local models,
    /// off for cloud (forced via `KORTEX_GROUNDING` / `KORTEX_ABSTAIN`).
    pub(crate) fn ground_final_answer(&self, text: String, is_local: bool) -> String {
        crate::domain::ai::reliability::finalize(&text, &self.ai_tools.get_root_path(), None, false, is_local)
    }

    pub async fn autonomous_loop(
        self: Arc<Self>,
        req: AiRequest,
        on_chunk: Option<Arc<dyn Fn(&str) + Send + Sync>>,
    ) -> Result<String> {
        let mut st = LoopState::new(req, on_chunk);
        early!(self.begin_run(&mut st).await?);
        early!(self.prepare_run(&mut st).await?);
        let budget = crate::domain::ai::memory_budget::MemoryBudget::new(
            crate::domain::ai::memory_budget::BudgetConfig::default(),
        );
        for iteration in 0..st.max_iterations {
            if !self.within_budget(&budget, iteration) {
                break;
            }
            step!(self.prepare_turn(&mut st, iteration).await?);
            let request = self.build_turn_request(&mut st, iteration).await?;
            step!(self.call_model(&mut st, &request, iteration).await?);
            step!(self.interpret_response(&mut st).await?);
            if st.chat_message.tool_calls.is_some() {
                step!(self.run_tool_calls(&mut st, iteration).await?);
            } else {
                step!(self.text_turn(&mut st, iteration).await?);
            }
        }
        self.finish_without_answer(&mut st).await
    }
}
