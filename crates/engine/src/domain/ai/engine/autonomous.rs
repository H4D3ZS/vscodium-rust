//! The autonomous agent loop (tool-use orchestration).
use anyhow::{anyhow, Result};
use futures::StreamExt;
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use super::agent_loop::slash::SlashResult;
use super::agent_loop::PromptParts;
use super::agent_loop::{early, COLD_START_SECS, step, ToolRun, MAX_REFUSAL_REFRAMES};
pub use super::guards::*;
pub use super::subagent::*;
pub(crate) use super::domain_tools::*;
use super::types::*;
use super::sentient::{Sentient, LOCAL_ESSENTIAL_TOOLS};
use super::streaming::push_chat_stream;
use crate::domain::safe_io::drain_front_to_cap;


/// Bounds concurrent fire-and-forget auto-learn tasks: an agent writing a
/// burst of files must not spawn one unbounded task per write.
pub(crate) static AUTO_LEARN_PERMITS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);






impl Sentient {
    /// Final anti-hallucination pass on an agent-loop answer: ground file/symbol
    /// references against the real workspace and, when configured, qualify or
    /// withhold a low-confidence ungrounded claim. Mirrors the single-shot path
    /// (`streaming.rs` `single_shot_completion`), which was previously the ONLY
    /// place `reliability::finalize` ran — the agent loop's own final answers
    /// bypassed it entirely. Defaults ON for local models, off for cloud (either
    /// forced via `KORTEX_GROUNDING` / `KORTEX_ABSTAIN`); a no-op when both are off.
    pub(crate) fn ground_final_answer(&self, text: String, is_local: bool) -> String {
        crate::domain::ai::reliability::finalize(
            &text,
            &self.ai_tools.get_root_path(),
            None,
            false,
            is_local,
        )
    }

    pub async fn autonomous_loop(
        self: Arc<Self>,
        req: AiRequest,
        on_chunk: Option<Arc<dyn Fn(&str) + Send + Sync>>
    ) -> Result<String> {
        let mut st = super::agent_loop::LoopState::new(req, on_chunk);
        st.request_id = uuid::Uuid::new_v4()
            .to_string()
            .chars()
            .take(8)
            .collect::<String>();
        // Lemonade omni collections (e.g. LMX-Omni-5.5B-Lite) must be resolved to
        // their LLM component before chatting — sending the collection name force-
        // loads whisper/TTS/image and fails. Mirrors the official Lemonade app.
        if st.req.provider.to_lowercase() == "lemonade" {
            let resolved = self.resolve_lemonade_chat_model(&st.req).await;
            if resolved != st.req.model {
                println!(
                    "[{}] Lemonade collection '{}' → LLM component '{}'",
                    st.request_id, st.req.model, resolved
                );
                st.req.model = resolved;
            }
        }
        println!(
            "[{}] AI Loop starting for provider: {}, model: {}",
            st.request_id, st.req.provider, st.req.model
        );
        // Always refresh file/memory caches at the start of each request so
        // the AI sees the current state of the workspace, not a stale snapshot.
        {
            let mut c = self.project_files_cache.lock().await; *c = None;
            let mut c = self.workspace_memory_cache.lock().await; *c = None;
            let mut c = self.global_brain_cache.lock().await; *c = None;
        }
        
        // --- COMPLETION MODE BYPASS (Low-Latency FIM) ---
        if st.req.mode.as_deref() == Some("Completion") {
            println!("[AI] Completion mode bypass activated for {}", st.req.model);
            return self.single_shot_completion(st.req).await;
        }

        // Detect "local quantized model" providers early — used throughout the
        // function for budget decisions. The native /api backends (the antigravity local proxy,
        // AND the local DeepSeek-ANE server (llama.cpp / MLX on Apple Silicon)
        // all share the same constraints: limited context, smaller model so
        // the tool catalog must be trimmed, prompts kept lean.
        let p = st.req.provider.to_lowercase();
        st.is_local_provider = p == "antigravity"
            || p == "kortex"
            || p == "deepseek-ane"
            || p == "deepseek_ane"
            || p == "ds2-ane"
            || p == "lemonade"
            || p == "huggingface"
            || st.req.model.to_lowercase().contains("tartarus")
            || st.req.model.to_lowercase().contains("bonsai")
            || st.req.model.to_lowercase().ends_with(".gguf");

        st.is_ultra_small = st.req.model.to_lowercase().contains("tartarus")
            || st.req.model.to_lowercase().contains("0.5b")
            || st.req.model.to_lowercase().contains("1.5b")
            || st.req.model.to_lowercase().contains("tiny");

        st.task_desc = st.req.messages.iter().rev()
            .find(|m| m.role == "user")
            .and_then(|m| m.content.as_ref())
            .map(|c| c.as_str().to_lowercase())
            .unwrap_or_default();

        st.is_social_turn = {
            let t = st.task_desc.trim();
            t == "hello" || t == "hi" || t == "hey" || t == "yo" || t == "greetings"
                || t.starts_with("hello ") || t.starts_with("hi ") || t.starts_with("hey ")
                || t == "who are you" || t == "what are you" || t == "help" || t == "thanks" || t == "thank you"
                || t.contains("introduce yourself") || t.contains("who are you") || t.contains("what are you")
                || t.contains("what can you do") || t.contains("tell me about yourself")
                || t == "ping" || t == "test" || t.contains("are you alive") || t.contains("are you working")
        };

        // Offload preflight: predict CPU-spill BEFORE the run. A dense model that
        // spills to CPU on a small GPU can sit in silent prefill for minutes (the
        // gemma-12B-on-8GB stall). Warn the user up front and remember the hint so
        // a later stall can be attributed to offload rather than a dead server.
        st.offload_stall_hint = if st.is_local_provider {
            let pf = crate::gpu_offload::offload_preflight(&st.req.provider, &st.req.model);
            if pf.is_warning() {
                println!("[{}] OFFLOAD PREFLIGHT ({:?}): {}", st.request_id, pf.risk, pf.message);
                self.emit_event("ai-offload-warning", json!({
                    "provider": st.req.provider,
                    "model": st.req.model,
                    "risk": format!("{:?}", pf.risk),
                    "message": pf.message,
                    "recommended_n_gpu_layers": pf.recommended_ngl,
                    "detected_vram_gb": pf.detected_vram_gb,
                    "param_billions": pf.param_billions,
                }));
                Some(pf.message)
            } else {
                None
            }
        } else {
            None
        };

        // Connectivity preflight: a down local server or an unloaded model is the
        // other silent-stall cause. Fail fast with a clear error when unreachable;
        // warn (reusing the offload-warning channel) when the model isn't listed.
        if st.is_local_provider {
            match self
                .local_connectivity_preflight(&st.req.provider, &st.req.model)
                .await
            {
                Ok(Some(warn)) => {
                    println!("[{}] CONNECTIVITY PREFLIGHT: {}", st.request_id, warn);
                    self.emit_event("ai-offload-warning", json!({
                        "provider": st.req.provider,
                        "model": st.req.model,
                        "risk": "ModelNotLoaded",
                        "message": warn,
                    }));
                }
                Ok(None) => {}
                Err(e) => {
                    println!("[{}] CONNECTIVITY PREFLIGHT FAILED: {}", st.request_id, e);
                    return Err(e);
                }
            }
        }

        (st.project_path, st.project_name, st.files_list) = {
            let root_inner = self.ai_tools.get_root_path();
            let path = root_inner.to_string_lossy().to_string();
            let name = root_inner
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "this project".to_string());

        let mut files = self.memory_store.get_project_tree().await;
        if files.is_empty() {
            // Fallback: root listing if index is dormant
            if let Ok(entries) = std::fs::read_dir(&root_inner) {
                for entry in entries.flatten() {
                    if let Ok(n) = entry.file_name().into_string() {
                        files.push(n);
                    }
                }
            }
        }
        files.sort();
        let list = files.join(", ");
        {
            let mut cache = self.project_files_cache.lock().await;
            *cache = Some(list.clone());
        }
        (path, name, list)
        };
        st.root = self.ai_tools.get_root_path();

        st.project_memory = if st.is_social_turn {
            String::new()
        } else {
            let mut cache = self.workspace_memory_cache.lock().await;
            if let Some(c) = &*cache {
                c.clone()
            } else {
                let mut mem = String::new();
                let memory_files = ["MEMORY.md", "GEMINI.md", "AGENTS.md", "CLAUDE.md", ".agent/memory.md"];
                for file_name in memory_files {
                    let memory_path = st.root.join(file_name);
                    if memory_path.exists() {
                        if let Ok(content) = std::fs::read_to_string(&memory_path) {
                            let max_f = if st.is_ultra_small { 300 } else { 3000 };
                            let snippet = if content.len() > max_f {
                                format!("{}...(truncated)", truncate_bytes(&content, max_f))
                            } else { content };
                            mem.push_str(&format!("\n### Workspace Memory: {}\n{}\n", file_name, snippet));
                        }
                    }
                }
                
                // Inject file tree summary — skip for ultra-small models to limit prompt tokens
                let tree = self.memory_store.get_project_tree().await;
                if !tree.is_empty() && !st.is_ultra_small {
                    let display = tree.iter().take(50).cloned().collect::<Vec<_>>();
                    let tree_summary = format!(
                        "Project ({} files total, top 50 shown):\n{}{}",
                        tree.len(),
                        display.join("\n"),
                        if tree.len() > 50 { format!("\n... +{} more", tree.len() - 50) } else { String::new() }
                    );
                    mem.push_str(&format!("\n### codebase_index:\n{}\n", tree_summary));
                }

                *cache = Some(mem.clone());
                mem
            }
        };

        // Load Global Brain Memory (Cached) - skip for social turns or ultra small models
        if !st.is_social_turn && !st.is_ultra_small {
            let mut cache = self.global_brain_cache.lock().await;
            if let Some(c) = &*cache {
                st.project_memory.push_str(c);
            } else {
                let mut brain_mem = String::new();
                let brain_file_cap = if st.is_local_provider { 400 } else { 2_500 };
                if let Ok(entries) = std::fs::read_dir(&self.brain_dir) {
                    for entry in entries.flatten() {
                        let path = entry.path();
                        if path.is_file() && path.extension().and_then(|s| s.to_str()) == Some("md") {
                            if let Ok(content) = std::fs::read_to_string(&path) {
                                let name = path.file_name().unwrap_or_default().to_string_lossy();
                                let snippet = if content.len() > brain_file_cap {
                                    let t: String = content.chars().take(brain_file_cap).collect();
                                    format!("{}...", t)
                                } else {
                                    content
                                };
                                brain_mem.push_str(&format!("\n### Brain ({}):\n{}\n", name, snippet));
                            }
                        }
                    }
                }
                *cache = Some(brain_mem.clone());
                st.project_memory.push_str(&brain_mem);
            }
        }

        // Load Knowledge Briefs — query-relevant + recency-ranked, capped for
        // local models. Skip for social turns.
        if !st.is_social_turn {
            let kb_query = st.req
                .messages
                .iter()
                .rev()
                .find(|m| m.role == "user")
                .and_then(|m| m.content.as_ref().map(|c| c.as_str().to_string()))
                .unwrap_or_default();
            let kb_cap = if st.is_ultra_small { 200 } else if st.is_local_provider { 1000 } else { 5_000 };
            if let Ok(distilled) = self.knowledge_distiller.load_relevant(&kb_query, kb_cap) {
                if !distilled.is_empty() {
                    st.project_memory.push_str(&distilled);
                }
            }
        }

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
            } else {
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
                        super::prefix_cache::indexed_hint(indexed_count),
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

        // Retrieve relevant Kortex context based on the user's latest message.
        // This is already compact via retrieve_context (top-5 slots, ~800 chars max each).
        if !st.is_social_turn {
            if let Some(last_msg) = st.req.messages.last() {
                if let Some(content) = &last_msg.content {
                    let query = content.as_str();
                    if !query.is_empty() {
                        let relevant = self.memory_store.retrieve_context(query).await;
                        if !relevant.is_empty() {
                            st.project_memory.push_str(&format!(
                                "\n### RELEVANT PRIOR KNOWLEDGE:\n{}\n",
                                relevant
                            ));
                        }
                    }
                }
            }
        }

        // IMPORTANT: project_memory is NOT arbitrarily truncated here.
        // The Kortex gist (build_compact_gist) is already ~100 tokens.
        // Raw file dumps above are capped per-source to prevent prompt-eval lag.
        // All together this should stay well under 4K tokens for local models.
        self.explore_context(&mut st).await;
        self.init_counters(&mut st).await;
        early!(self.merge_history(&mut st).await?);
        self.load_tools(&mut st).await;
        self.trim_tools(&mut st).await;
        // 4. System Prompt Logic
        let has_custom_system = st.messages.iter().any(|m| m.role == "system");
        if !has_custom_system {
            let mut pp = PromptParts::default();
            self.prompt_template(&mut st, &mut pp).await;

            self.prompt_inputs(&mut st, &mut pp).await;

            self.mode_sections(&mut st, &mut pp).await;
            self.select_prompt(&mut st, &mut pp).await;

            self.refine_prompt(&mut st, &mut pp).await;
            self.repo_map_prompt(&mut st, &mut pp).await;
            self.finalize_prompt(&mut st, &mut pp).await;
        }

        self.init_run_state(&mut st).await;
        self.detect_intent(&mut st).await;
        self.plan_run(&mut st).await;
        // ── Refusal recovery state ───────────────────────────────────────────
        // On a moralizing decline of an authorized action, reframe the
        // authorization and retry on the SAME model (bounded). We never switch
        // the user's chosen model.
        st.refusal_reframes = 0;

        // Loop for up to max_iterations of message generation and tool execution
        // Initialize memory budget with circuit breaker
        let budget = crate::domain::ai::memory_budget::MemoryBudget::new(
            crate::domain::ai::memory_budget::BudgetConfig::default()
        );

        for iteration in 0..st.max_iterations {
            // Memory budget check with circuit breaker
            budget.update_rss();
            budget.reset_iteration();
            if !budget.should_continue() {
                let state = budget.state();
                let rss_mb = budget.current_rss() / (1024 * 1024);
                println!("[AI] Circuit breaker tripped ({:?}) at iteration {iteration}, RSS={rss_mb}MB — stopping.", state);
                self.emit_event("ai-error", json!({
                    "error": format!("Memory budget exceeded (RSS: {rss_mb}MB, state: {:?}). Stopping to prevent crash.", state)
                }));
                break;
            }

            self.prepare_messages(&mut st, iteration).await;
            self.tool_nudges(&mut st, iteration).await;
            self.fable_prompts(&mut st, iteration).await;
            self.reflection_checkpoint(&mut st, iteration).await;
            step!(self.begin_step(&mut st, iteration).await?);
            self.phase_wrap(&mut st, iteration).await;

            step!(self.select_route(&mut st, iteration).await?);
            self.fit_tool_results(&mut st).await;
            self.detect_compat(&mut st).await;
            self.inject_plan_directive(&mut st, iteration).await;
            self.phase_telemetry(&mut st, iteration).await;

            self.build_system_blocks(&mut st, iteration).await;
            self.fit_context(&mut st, iteration).await;
            st.payload = if st.active_provider.to_lowercase() == "anthropic" {
                self.anthropic_payload(&mut st).await
            } else {
                self.openai_system(&mut st).await;
                self.openai_messages(&mut st).await;
                self.openai_body(&mut st).await
            };

            self.apply_reasoning(&mut st).await;
            self.adapt_local_tools(&mut st).await;

            self.inject_tools(&mut st).await?;

            self.force_tool_choice(&mut st).await;

            self.resolve_target(&mut st).await?;
            let request = self.build_request(&mut st).await;

            self.log_payload(&mut st).await;

            step!(self.send_request(&mut st, &request, iteration).await?);

            step!(self.check_status(&mut st, &request).await?);

            st.full_content = String::new();
            // Thinking models (e.g. Qwen3.5-MTP via Lemonade) may stream the whole
            // turn into `reasoning_content` and leave `content` empty. Buffer it so we
            // can promote it to the answer if no real content/tool-call ever arrives.
            st.reasoning_buf = String::new();
            st.native_tool_calls = Vec::new(); // Accumulate native tool calls
            st.stream.sse_lines_seen = 0usize; // SSE lines that actually arrived (stall + empty-stream detection)
            // Anthropic streaming: track in-progress tool_use blocks by index
            st.stream.anthropic_tool_builders = std::collections::HashMap::new(); // index -> (id, name, partial_json)

            // Check if the response is actually an error disguised as HTTP 200.
            step!(self.check_json_error(&mut st).await?);

            step!(self.read_stream(&mut st, iteration).await?);
            step!(self.validate_stream(&mut st).await?);
            self.promote_reasoning(&mut st).await;
            self.emit_final_progress(&mut st).await;
            self.clean_thinking(&mut st).await;
            self.record_assistant(&mut st).await;
            self.parse_fallback_tools(&mut st).await;
            // Process tool calls if present
            if st.chat_message.tool_calls.is_some() {
                step!(self.run_tool_calls(&mut st, iteration).await?);
            } else {
                // No tool calls, AI just answered.
                step!(self.text_turn(&mut st, iteration).await?);
            }
        } // end of iteration loop

        // Gracefully return the last assistant message if we hit the iteration ceiling
        let last_content = {
            let state = self.conversation_state.lock().await;
            state.iter().rev()
                .find(|m| m.role == "assistant" && m.content.as_ref().map(|c| !c.to_text().trim().is_empty()).unwrap_or(false))
                .and_then(|m| m.content.as_ref())
                .map(|c| c.to_text())
                .unwrap_or_default()
        };
        println!("[AI] Max iterations ({}) reached. Returning last response.", st.max_iterations);
        // Prefer the best captured answer (incl. promoted reasoning) over an empty
        // or placeholder turn so a thinking model never ends with "(no response)".
        let return_res = if !last_content.trim().is_empty() {
            last_content
        } else if !st.best_response.trim().is_empty() {
            st.best_response
        } else {
            "Iteration limit reached. Mission may be incomplete.".to_string()
        };

        if !return_res.trim().is_empty() {
            let assistant_msg = ChatMessage {
                role: "assistant".to_string(),
                content: Some(MessageContent::Text(return_res.clone())),
                tool_calls: None,
                tool_call_id: None,
                metadata: None,
            };
            self.memory_store.store_message(&assistant_msg).await;
        }
        self.memory_store.flush_to_disk().await;
        Ok(self.ground_final_answer(return_res, st.is_local_provider))
    }

}


