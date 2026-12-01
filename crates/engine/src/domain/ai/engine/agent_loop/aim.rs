use super::{sub, Flow, LoopState, PromptParts, ToolRun};
use crate::domain::ai::engine::autonomous::*;
use crate::domain::ai::engine::sentient::{Sentient, LOCAL_ESSENTIAL_TOOLS};
use crate::domain::ai::engine::streaming::push_chat_stream;
use crate::domain::ai::engine::types::*;
use crate::domain::safe_io::drain_front_to_cap;
use anyhow::{anyhow, Result};
use futures::StreamExt;
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use std::sync::Arc;

impl Sentient {

    pub(crate) async fn aim_map(&self, st: &mut LoopState) {
        let user_prompt_chars = st.req
            .messages
            .iter()
            .rev()
            .find(|m| m.role == "user")
            .and_then(|m| m.content.as_ref())
            .map(|c| c.as_str().len())
            .unwrap_or(0);
        {
            let indexed_count = st.aim_indexed_files;

            // TOTAL-RECALL codebase map (not lossy RAG): inject the COMPLETE map
            // of every file + every symbol, sized to ~35% of the model's context
            // window (4 chars/token), capped at 300KB. This gives the agent
            // persistent, accurate knowledge of the whole codebase every turn —
            // it answers structure/location questions instantly and only reads
            // exact file bodies on demand.
            let ctx_tokens = Self::model_context_limit(&st.req.model).max(8000);
            // ~35% of context (4 chars/token) is the LOCAL total-recall budget.
            let raw_budget = (ctx_tokens.saturating_mul(4)).saturating_mul(35) / 100;
            let is_local_map = st.is_local_provider || Self::is_small_model_name(&st.req.model);
            let compact_gist = self.memory_store.build_compact_gist().await;

            if is_local_map {
                self.aim_local_map(st, indexed_count, raw_budget, user_prompt_chars).await;
            } else {
                self.aim_cloud_map(st, indexed_count).await;
            }

            // Conversation/decision memory (recent slots) — complements the map.
            if !st.is_social_turn && !compact_gist.is_empty() {
                st.project_memory.push_str(&format!("\n### RECENT MEMORY (decisions/state):\n{}\n", compact_gist));
            }

            let hermes_skills_block = if st.is_social_turn || st.is_ultra_small {
                String::new()
            } else {
                crate::hermes_skills::build_skills_catalog_for_prompt(48)
            };
            if !hermes_skills_block.is_empty() {
                st.project_memory.push_str(&hermes_skills_block);
            }

            // Distilled knowledge summary from Kortex AIM memory (decisions, lessons, prior tasks).
            // Budgeted: ~1500 chars for local/small models for fast first token, 4000 for cloud.
            let kortex_summary = self.memory_store.get_knowledge_summary().await;
            if !kortex_summary.is_empty() && !st.is_social_turn {
                let limit = if st.is_ultra_small {
                    400
                } else if st.is_local_provider || Self::is_small_model_name(&st.req.model) {
                    1500
                } else {
                    4000
                };
                if kortex_summary.chars().count() > limit {
                    let capped: String = kortex_summary.chars().take(limit).collect();
                    st.project_memory.push_str(&capped);
                    st.project_memory.push_str("\n…(knowledge summary truncated — call `aim_pack_context` for the full brain)\n");
                } else {
                    st.project_memory.push_str(&kortex_summary);
                }
            }
        }

        // (Removed) The neural gist token is a base64-encoded embedding vector. Cloud
        // text APIs (Claude/Gemini) cannot decode an embedding back into meaning, so
        // injecting it was pure wasted tokens (and noise in the prompt). True gist-token /
        // soft-prompt compression only works on LOCAL models where we control the forward
        // pass / KV cache — that is the aim-proxy path on :1536, not a text API. So the
        // gist is injected as the compact text spans above, not as an opaque vector.

    }

    pub(crate) async fn aim_prune(&self, st: &mut LoopState) {
        // ── Kortex AIM Brain Injection ────────────────────────────────────────
        // The compact gist is ~100 tokens. Always inject for ALL providers —
        // even 8K-context local models can afford it. Only the verbose full
        // knowledge summary (thousands of tokens) is gated to cloud models.
        let tree_before;
        (tree_before, st.aim_indexed_files) = self
            .memory_store
            .prune_project_tree_to_workspace(&self.ai_tools.get_root_path())
            .await;
        if tree_before > st.aim_indexed_files && tree_before.saturating_sub(st.aim_indexed_files) >= 10 {
            st.project_memory.push_str(&format!(
                "\n### AIM STALE PATH WARNING\n\
                 Removed {} paths from the index that do NOT exist in this workspace \
                 ({} → {}). Do NOT read ARCHITECTURE.md/CLAUDE.md unless listed below. \
                 Re-index via Kortex if the tree looks incomplete.\n",
                tree_before - st.aim_indexed_files,
                tree_before,
                st.aim_indexed_files
            ));
        }
        if tree_before > 0 && st.aim_indexed_files == 0 {
            st.project_memory.push_str(
                "\n### AIM INDEX EMPTY FOR THIS WORKSPACE\n\
                 The .aim file referenced another project — all paths were pruned. \
                 Re-index this folder (status bar Index) before gap analysis. \
                 Until then, use search_codebase / vector search, not phantom root docs.\n",
            );
        }
    }

    /// LOCAL: total-recall codebase map sized for a fast first token.
    async fn aim_local_map(&self, st: &mut LoopState, indexed_count: usize, raw_budget: usize, user_prompt_chars: usize) {
                // LOCAL: total-recall map, but sized for FAST FIRST-TOKEN. A large map on a
                // small model means a long prompt-eval before the first token — which reads
                // as "stuck/Thinking…". Keep it tight; the agent pulls more via
                // aim_query_spans / grep / view_file on demand.
                // When the user pastes a long spec (capstone objectives, etc.), shrink BRAIN
                // so prompt + tools fit inside num_ctx.
                let map_chars = if st.is_social_turn {
                    0
                } else if st.is_ultra_small {
                    800
                } else if user_prompt_chars > 8_000 {
                    2_000
                } else if user_prompt_chars > 3_000 {
                    4_000
                } else if Self::is_small_model_name(&st.req.model) {
                    raw_budget.min(8_000)   // ~2K tokens — snappy on 3B–7B local models
                } else {
                    raw_budget.min(14_000)
                };
                let codebase_map = self.memory_store.build_full_codebase_map(map_chars).await;
                if indexed_count > 0 && !codebase_map.is_empty() {
                    st.project_memory.push_str(
                        "\n### BRAIN (Kortex AIM — COMPLETE codebase memory, zero-grep)\n\
                         You already KNOW this codebase from the map below (every file + symbol).\n\
                         Answer structure/location questions directly from it — do NOT grep/list_files\n\
                         to orient. Only `view_file` to read an exact body, or `aim_query_spans` for more.\n",
                    );
                    st.project_memory.push_str(&codebase_map);
                    if codebase_map.contains("truncated") {
                        st.project_memory.push_str(&format!(
                            "\nTree summary ({} total paths): {}\n",
                            indexed_count,
                            self.memory_store.get_project_tree_summary().await
                        ));
                    }
                    st.project_memory.push('\n');
                } else if !st.is_social_turn && !st.is_ultra_small {
                    st.project_memory.push_str(
                        "\n### BRAIN (Kortex AIM — workspace not yet indexed)\n\
                         Call `trigger_workspace_index` to build the memory, or use normal file tools.\n",
                    );
                }
    }

    /// CLOUD: metered per token, so only a minimal gist plus request-relevant spans.
    async fn aim_cloud_map(&self, st: &mut LoopState, indexed_count: usize) {
                // CLOUD: metered per token. Injecting the full 300KB map every turn is the
                // reason AIM bloated cloud spend (gap #2). Inject only a compact structure
                // summary + the AIM spans relevant to THIS request (~a few KB). The agent
                // pulls more via aim_query_spans / view_file on demand — zero-grep preserved
                // for what matters, ~90% fewer tokens than the full map.
                if indexed_count > 0 {
                    let query_for_spans = st.req.messages.iter().rev()
                        .find(|m| m.role == "user")
                        .and_then(|m| m.content.as_ref().map(|c| c.as_str().to_string()))
                        .unwrap_or_default();
                    // Minimal gist: only the top-6 request-relevant spans, terse (≤60-char
                    // previews). Everything else is fetched on demand via aim_query_spans /
                    // view_file — near-zero upfront footprint instead of the full map.
                    let gist_spans = self.memory_store.query_relevant_spans(&query_for_spans, 6, 60).await;
                    st.project_memory.push_str(&format!(
                        "\n### BRAIN (Kortex AIM gist — {}, zero-grep)\n\
                         This is a MINIMAL gist: only the spans relevant to the current request.\n\
                         For anything not listed, call `aim_query_spans(\"<symbol/topic>\")` or `view_file`\n\
                         — do NOT grep/list_files to orient.\n",
                        crate::domain::ai::engine::prefix_cache::indexed_hint(indexed_count),
                    ));
                    if !gist_spans.is_empty() {
                        st.project_memory.push_str(&format!("{}\n", gist_spans));
                    } else {
                        // No keyword hit → tight 800-char project summary as the gist.
                        let tree_summary = self.memory_store.get_project_tree_summary().await;
                        let capped: String = tree_summary.chars().take(800).collect();
                        if !capped.is_empty() {
                            st.project_memory.push_str(&format!("{}\n", capped));
                        }
                    }
                } else {
                    st.project_memory.push_str(
                        "\n### BRAIN (Kortex AIM — workspace not yet indexed)\n\
                         Call `trigger_workspace_index` to build the memory, or use normal file tools.\n",
                    );
                }
    }
}
