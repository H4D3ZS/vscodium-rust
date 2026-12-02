//! The autonomous agent loop (tool-use orchestration). The work lives in the
//! phase modules under `agent_loop/`; this file only sequences them.
use super::agent_loop::{early, step, LoopState};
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
        // Chat history belongs to the selected conversation in the caller.
        let persist = !matches!(req.mode.as_deref(), Some("Completion" | "Ask" | "Chat" | SOURCE_REVIEW_MODE));
        let mut st = LoopState::new(req, on_chunk);
        let result = self.run_loop(&mut st).await;
        if persist {
            self.memory_store.flush_to_disk().await;
        }
        result
    }

    /// The phase sequence. Every exit goes back through `autonomous_loop`, which
    /// flushes memory; `st` owns the YOLO guard, so dropping it restores YOLO.
    async fn run_loop(&self, st: &mut LoopState) -> Result<String> {
        early!(self.begin_run(st).await?);
        early!(self.prepare_run(st).await?);
        let budget = crate::domain::ai::memory_budget::MemoryBudget::new(
            crate::domain::ai::memory_budget::BudgetConfig::default(),
        );
        for iteration in 0..st.max_iterations {
            if !self.within_budget(&budget, iteration) {
                break;
            }
            if let Some(stop) = self.budget_stop(st) {
                return Ok(stop);
            }
            step!(self.prepare_turn(st, iteration).await?);
            let request = self.build_turn_request(st, iteration).await?;
            st.budget.charge_request(st.payload.to_string().len());
            step!(self.call_model(st, &request, iteration).await?);
            st.budget.charge_response(st.full_content.len() + st.reasoning_buf.len());
            step!(self.interpret_response(st).await?);
            if st.chat_message.tool_calls.is_some() {
                step!(self.run_tool_calls(st, iteration).await?);
            } else {
                step!(self.text_turn(st, iteration).await?);
            }
        }
        self.finish_without_answer(st).await
    }
}
