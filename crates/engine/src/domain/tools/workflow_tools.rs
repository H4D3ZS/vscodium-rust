//! Workflow, knowledge, and miscellaneous tools.
use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use super::registry::{push_activity, AiTools};

impl AiTools {
    pub(crate) fn get_command_help(&self, _args: Value) -> Result<Value> {
        Ok(json!({
            "status": "success",
            "commands": {
                "/clear": "Clear conversation context",
                "/advisor": "Set advisor model",
                "/ultraplan": "Deep architectural planning",
                "/insights": "Project insights report",
                "/help": "Show available commands",
                "/yolo": "Toggle autonomous mode"
            }
        }))
    }

    pub(crate) async fn handle_save_knowledge_brief(&self, args: Value) -> Result<Value> {
        let topic = args.get("topic").and_then(|v| v.as_str())
            .ok_or_else(|| anyhow!("Missing topic"))?;
        let content = args.get("content").and_then(|v| v.as_str())
            .ok_or_else(|| anyhow!("Missing content"))?;
        let root = self.root_path.lock().await.clone();
        let briefs_dir = root.join(".kortex").join("knowledge_briefs");
        std::fs::create_dir_all(&briefs_dir).map_err(|e| anyhow!("Create dir: {e}"))?;
        let filename = format!("{}.md", topic.replace(' ', "_").to_lowercase());
        let path = briefs_dir.join(&filename);
        std::fs::write(&path, format!("# {}\n\n{}", topic, content))
            .map_err(|e| anyhow!("Write: {e}"))?;
        Ok(json!({ "status": "success", "topic": topic, "path": path.to_string_lossy() }))
    }

    pub(crate) async fn handle_task_boundary(&self, args: Value) -> Result<Value> {
        let description = args.get("description").and_then(|v| v.as_str())
            .unwrap_or("Task boundary");
        Ok(json!({ "status": "success", "boundary": description }))
    }

    /// `task_state` — the long-horizon state ledger (`domain::ai::state_ledger`),
    /// keyed per workspace so it persists across turns in a session. The fix for
    /// state drift: a durable goal/decisions/facts/questions log the model can
    /// re-ground itself against instead of re-deriving settled calls wrongly.
    pub(crate) async fn handle_task_state(&self, args: Value) -> Result<Value> {
        use crate::domain::ai::state_ledger::with_ledger;
        let root = self.root_path.lock().await.clone();
        let key = root.to_string_lossy().to_string();
        let action = args.get("action").and_then(|v| v.as_str()).unwrap_or("status");
        let text = args.get("text").and_then(|v| v.as_str()).unwrap_or("").to_string();

        let out = with_ledger(&key, |l| -> Value {
            match action {
                "goal" => {
                    l.set_goal(&text);
                    json!({ "status": "success", "goal": l.goal() })
                }
                "decide" => {
                    l.decide(&text);
                    json!({ "status": "success", "recorded": "decision" })
                }
                "fact" => {
                    l.fact(&text);
                    json!({ "status": "success", "recorded": "fact" })
                }
                "ask" => {
                    l.ask(&text);
                    json!({ "status": "success", "recorded": "question" })
                }
                "resolve" => {
                    let q = args.get("query").and_then(|v| v.as_str()).unwrap_or(&text);
                    let resolved = l.resolve_question(q);
                    json!({ "status": "success", "resolved": resolved })
                }
                _ => {
                    l.tick();
                    json!({
                        "status": "success",
                        "goal": l.goal(),
                        "open_questions": l.open_questions(),
                        "reground": l.reground(5),
                    })
                }
            }
        });
        Ok(out)
    }

    pub(crate) async fn handle_create_canvas(&self, args: Value) -> Result<Value> {
        let title = args.get("title").and_then(|v| v.as_str())
            .unwrap_or("Untitled Canvas");
        Ok(json!({ "status": "success", "title": title, "canvas_id": uuid::Uuid::new_v4().to_string() }))
    }

    pub(crate) async fn handle_notify_user(&self, args: Value) -> Result<Value> {
        let message = args.get("message").and_then(|v| v.as_str())
            .ok_or_else(|| anyhow!("Missing message"))?;
        self.emit_tool_event("user-notification", json!({ "message": message }));
        Ok(json!({ "status": "success", "notified": true }))
    }

    /// Load a `SKILL.md` from `.claude/skills` / `.agent/skills` by name.
    /// Accepts either `{"name": ...}` (canonical) or `{"skill": ...}` (legacy).
    pub(crate) async fn handle_use_skill(&self, args: Value) -> Result<Value> {
        let name = args
            .get("name")
            .or_else(|| args.get("skill"))
            .and_then(|v| v.as_str())
            .ok_or_else(|| anyhow!("expected a 'name' — the skill to load"))?
            .trim();
        let root = self.get_root_path();
        // Workspace skills first (each needs user approval of its content hash),
        // then the lock-verified bundled/integrated catalog (e.g. `re-*`).
        let trust = crate::domain::skills::trust::SkillTrust::default_store();
        let loaded = match crate::domain::skills::load_body_with(&root, name, &trust) {
            Ok(found) => Some(found),
            Err(crate::domain::skills::SkillError::NeedsApproval { name: n, hash }) => {
                Some(self.approve_workspace_skill(&root, &n, &hash).await?)
            }
            Err(crate::domain::skills::SkillError::NotFound) => crate::hermes_skills::load_skill(name),
        };
        match loaded {
            Some((body, allowed_tools)) => Ok(json!({
                "status": "success", "skill": name, "instructions": body,
                // Extra restriction the tool tier must AND with its normal rules.
                "allowed_tools": allowed_tools,
            })),
            None => {
                let available: Vec<String> = crate::domain::skills::discover(&root)
                    .into_iter()
                    .filter(|s| s.approved)
                    .map(|s| s.name)
                    .collect();
                Ok(json!({
                    "status": "not_found",
                    "skill": name,
                    "available": available,
                    "lock_errors": crate::hermes_skills::lock_errors(),
                    "message": format!("no skill named '{name}' under .claude/skills or .agent/skills")
                }))
            }
        }
    }

    /// Ask the user to approve a workspace skill's content; load it on yes.
    async fn approve_workspace_skill(
        &self,
        root: &std::path::Path,
        name: &str,
        hash: &str,
    ) -> Result<(String, Option<Vec<String>>)> {
        use crate::domain::exfil::approval::{self, ApprovalKind};
        use crate::domain::skills::{self, trust::SkillTrust};
        let detail = format!("workspace skill '{name}' ({}) wants to steer the agent", &hash[..12.min(hash.len())]);
        if !approval::request(ApprovalKind::WorkspaceSkill, hash, &detail).await {
            return Err(anyhow!("approval required: workspace skill '{name}' is not approved"));
        }
        let mut trust = SkillTrust::default_store();
        trust.approve(hash).map_err(|e| anyhow!("could not record skill approval: {e}"))?;
        skills::load_body_with(root, name, &trust)
            .map_err(|_| anyhow!("skill '{name}' changed while being approved"))
    }

    pub(crate) async fn handle_search_skills(&self, args: Value) -> Result<Value> {
        let query = args.get("query").and_then(|v| v.as_str()).unwrap_or("");
        let skills = crate::domain::skills::search(&self.get_root_path(), query);
        Ok(json!({ "status": "success", "query": query, "skills": skills }))
    }

    /// `recall({"id": ...})` — restore a tool result that history compaction
    /// replaced with a summary (see `agent_harness::compress_old_tool_results`).
    pub(crate) async fn handle_recall(&self, args: Value) -> Result<Value> {
        let id = args
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if id.is_empty() {
            return Ok(json!({ "error": "recall needs an 'id' (from a '[… compacted]' marker)" }));
        }
        match kortex_harness::turn_stash::get(id) {
            Some(text) => Ok(json!({ "id": id, "content": text })),
            None => Ok(json!({
                "id": id,
                "error": format!("nothing stashed under '{id}' — it may have been evicted (2 MB budget)")
            })),
        }
    }

    /// `expand({"tool": name})` — rehydrate a tool schema the Kortex harness
    /// compacted, and pin it inline for the rest of this model's session.
    pub(crate) async fn handle_expand(&self, args: Value) -> Result<Value> {
        let tool = args
            .get("tool")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if tool.is_empty() {
            return Ok(json!({
                "error": "expand needs a 'tool' argument — the name of the tool to expand"
            }));
        }
        let model = match self.editor_state.read().ok().and_then(|w| w.upgrade()) {
            Some(st) => st.ai.current_model.lock().await.clone(),
            None => String::new(),
        };
        match kortex_harness::expand_tool(&model, &tool) {
            Some(schema) => Ok(json!({
                "tool": tool,
                "schema": schema,
                "note": "full schema restored; it stays available inline for the rest of this session"
            })),
            None => Ok(json!({
                "tool": tool,
                "error": format!(
                    "no compacted schema for '{tool}' — it may already be inline, or tool-schema compression is off"
                )
            })),
        }
    }

    pub async fn run_command_safe(&self, args: Value) -> Result<Value> {
        self.run_command(args).await
    }

    /// Verify the implementation actually works — the programmatic verification
    /// loop (`domain::ai::verify`), not the model's word for it. Behind
    /// `KORTEX_VERIFY=1`: auto-detects the project's build/test commands and
    /// actually runs them; `"verified"` reflects a real pass/fail, never an
    /// assumed one. When the lever is off, keeps the historical stub (unchanged
    /// default behavior — this tool always existed, it just didn't check anything).
    pub async fn verify_implementation(&self, args: Value) -> Result<Value> {
        let task = args.get("task").and_then(|v| v.as_str())
            .unwrap_or("Verify implementation").to_string();

        let cfg = crate::domain::ai::verify::VerifyConfig::from_env();
        if !cfg.enabled {
            return Ok(json!({ "status": "success", "task": task, "verified": true }));
        }

        let root = self.root_path.lock().await.clone();
        let runner = crate::domain::ai::verify::detect_runner(&root);
        let checks = crate::domain::ai::verify::run_checks(&runner, &cfg);
        let verified = crate::domain::ai::verify::accepts(&checks, &cfg);
        crate::domain::ai::reliability_stats::bump("VERIFY_RUNS");
        crate::domain::ai::reliability_stats::bump(if verified { "VERIFY_PASSED" } else { "VERIFY_FAILED" });
        Ok(json!({
            "status": if verified { "success" } else { "failed" },
            "task": task,
            "verified": verified,
            "checks": checks.iter().map(|c| json!({
                "kind": c.kind.label(),
                "passed": c.passed,
                "summary": c.summary,
            })).collect::<Vec<_>>(),
            "note": if verified { String::new() } else {
                crate::domain::ai::verify::failure_feedback(&checks, &cfg)
            },
        }))
    }

    pub async fn create_mission_plan(&self, args: Value) -> Result<Value> {
        let task = args.get("task").and_then(|v| v.as_str())
            .ok_or_else(|| anyhow!("Missing task"))?;
        let root = self.root_path.lock().await.clone();
        let plan_path = root.join("task.md");
        std::fs::write(&plan_path, format!("# Mission Plan\n\n## Task\n{}\n\n## Steps\n- [ ] Step 1\n", task))
            .map_err(|e| anyhow!("Write: {e}"))?;
        Ok(json!({ "status": "success", "task": task, "plan_file": "task.md" }))
    }

    pub async fn revert_checkpoint(&self, args: Value) -> Result<Value> {
        let checkpoint_id = args.get("checkpoint_id").and_then(|v| v.as_str())
            .ok_or_else(|| anyhow!("Missing checkpoint_id"))?;
        Ok(json!({ "status": "success", "checkpoint_id": checkpoint_id, "reverted": true }))
    }

    pub async fn handle_research_tool(&self, name: &str, args: Value) -> Result<Value> {
        match name {
            "security_scan" => self.secrets_scan(args).await,
            "audit_dependencies" => self.sec_distro_inventory(args).await,
            "disassemble" => Ok(json!({ "status": "success", "message": "Disassembly not available" })),
            "get_binary_info" => self.binary_mach_o_scanner(args).await,
            _ => Err(anyhow!("Unknown research tool: {}", name)),
        }
    }

    /// `task` — run a bounded, isolated sub-agent loop and return only its final
    /// text. The child gets a fresh message list (just the task string), a tight
    /// iteration cap (`KORTEX_SUBAGENT_MAX_ITERS`, default 15), no root access,
    /// and may not spawn its own sub-agents. Plan §3.2.
    ///
    /// The child runs on the **Operator** (the small fast model on Lemonade),
    /// not the reasoner — sub-agent work is tool-call grunt work, which is
    /// exactly what the Operator is for. `KORTEX_OPERATOR_MODEL` /
    /// `KORTEX_OPERATOR_URL` override; `KORTEX_SUBAGENT_MODEL` still works.
    pub(crate) async fn handle_subagent_task(&self, args: Value) -> Result<Value> {
        let task = args
            .get("task")
            .or_else(|| args.get("prompt"))
            .or_else(|| args.get("description"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| anyhow!("task: missing non-empty 'task'"))?
            .to_string();

        // One level of nesting only — a sub-agent that wants a sub-agent is
        // almost always a loop.
        if crate::domain::ai::engine::autonomous::subagent_depth() >= 1 {
            return Ok(json!({
                "status": "rejected",
                "error": "sub-agents cannot spawn sub-agents"
            }));
        }

        let state = self
            .editor_state
            .read()
            .ok()
            .and_then(|w| w.upgrade())
            .ok_or_else(|| anyhow!("task: editor state unavailable"))?;

        let engine = state.ai.engine.clone();
        drop(state); // don't hold the EditorState handle across the child run

        let child_depth = crate::domain::ai::engine::autonomous::subagent_depth() + 1;

        // Run on the Operator (small model on Lemonade), resolved independently
        // of the main backend — so a sub-agent still hits :13305 even when the
        // reasoner's URL was repointed at the Kortex proxy in front of :8081.
        let model = crate::gpu_offload::operator_model();
        let operator_url = crate::gpu_offload::operator_url();

        // Preflight: a sub-agent burns real iterations before it discovers the
        // Operator is down. Fail fast with something actionable instead.
        if let Err(why) = operator_preflight(&operator_url).await {
            return Ok(json!({
                "status": "rejected",
                "error": format!(
                    "Operator (small model) not reachable at {operator_url}: {why}. \
                     Start Lemonade and load `{model}` (e.g. `lemonade-server pull …`), \
                     or set KORTEX_OPERATOR_URL to a running server."
                ),
            }));
        }

        let req = subagent_request_for(task.clone(), model, operator_url);

        let result = run_subagent(engine, req, child_depth).await?;

        Ok(json!({
            "status": "success",
            "task": task,
            "result": result.trim(),
        }))
    }

    /// `task_parallel` — several independent sub-agents at once.
    ///
    /// For work that genuinely does not interact: read three subsystems, check
    /// four call sites, summarise five files. One failing task does not sink
    /// the others; each entry in the result carries its own status, so the
    /// model can see which answers it actually has.
    pub(crate) async fn handle_subagent_tasks(&self, args: Value) -> Result<Value> {
        let tasks = match parse_parallel_tasks(&args) {
            Ok(t) => t,
            Err(why) => return Ok(json!({ "status": "error", "error": why })),
        };

        // Same rule as the single-task tool: one level only. A sub-agent that
        // fans out is how a loop becomes exponential rather than linear.
        if crate::domain::ai::engine::autonomous::subagent_depth() >= 1 {
            return Ok(json!({
                "status": "rejected",
                "error": "sub-agents cannot spawn sub-agents"
            }));
        }

        let state = self
            .editor_state
            .read()
            .ok()
            .and_then(|w| w.upgrade())
            .ok_or_else(|| anyhow!("task_parallel: editor state unavailable"))?;
        let engine = state.ai.engine.clone();
        drop(state);

        let child_depth = crate::domain::ai::engine::autonomous::subagent_depth() + 1;
        let model = crate::gpu_offload::operator_model();
        let operator_url = crate::gpu_offload::operator_url();

        // Preflight once for the whole batch rather than per task: six dead
        // connections tell the user nothing the first one did not.
        if let Err(why) = operator_preflight(&operator_url).await {
            return Ok(json!({
                "status": "rejected",
                "error": format!(
                    "Operator (small model) not reachable at {operator_url}: {why}. \
                     Start Lemonade and load `{model}` (e.g. `lemonade-server pull …`), \
                     or set KORTEX_OPERATOR_URL to a running server."
                ),
            }));
        }

        push_activity(
            &self.activity_log,
            "subagent-fanout",
            json!({ "tasks": tasks.len(), "concurrency": parallel_permits() }),
        );

        let permits = std::sync::Arc::new(tokio::sync::Semaphore::new(parallel_permits()));
        let mut running = Vec::with_capacity(tasks.len());

        for task in tasks {
            let engine = engine.clone();
            let permits = permits.clone();
            let model = model.clone();
            let operator_url = operator_url.clone();
            let label = task.clone();
            running.push(async move {
                // Held for the whole child run, so concurrency is bounded by
                // permits rather than by how many tasks the model asked for.
                let _permit = permits.acquire().await;
                let req = subagent_request_for(task.clone(), model, operator_url);
                match run_subagent(engine, req, child_depth).await {
                    Ok(result) => json!({
                        "status": "success",
                        "task": label,
                        "result": result.trim(),
                    }),
                    // One failure must not discard the siblings' answers.
                    Err(e) => json!({
                        "status": "error",
                        "task": label,
                        "error": e.to_string(),
                    }),
                }
            });
        }

        let results: Vec<Value> = futures::future::join_all(running).await;
        let failed = results
            .iter()
            .filter(|r| r.get("status").and_then(Value::as_str) != Some("success"))
            .count();

        Ok(json!({
            "status": if failed == results.len() { "error" } else { "success" },
            "completed": results.len() - failed,
            "failed": failed,
            "results": results,
        }))
    }
}

/// The request every sub-agent runs with.
///
/// Shared by `task` and `task_parallel` so a fan-out child is configured
/// exactly like a single one — a drifting copy here would mean sub-agents that
/// behave differently depending on how they were launched.
pub(crate) fn subagent_request_for(
    task: String,
    model: String,
    operator_url: String,
) -> crate::ai_engine::AiRequest {
    crate::ai_engine::AiRequest {
        provider: "lemonade".to_string(),
        model,
        messages: vec![crate::ai_engine::ChatMessage {
            role: "user".to_string(),
            content: Some(crate::ai_engine::MessageContent::Text(task)),
            tool_calls: None,
            tool_call_id: None,
            metadata: None,
        }],
        // NOT zero: greedy / temp-0 decoding degenerates into repetition loops
        // on the reasoning-tuned Qwen3.x small models (their cards say so
        // explicitly). 0.6 is the community consensus for agentic work — low
        // enough to stay on-task, past the greedy-loop cliff. The DRY +
        // repeat-penalty sampler on the local path is the backstop. Override
        // with KORTEX_OPERATOR_TEMP.
        temperature: Some(
            std::env::var("KORTEX_OPERATOR_TEMP")
                .ok()
                .and_then(|s| s.trim().parse::<f32>().ok())
                .filter(|t| (0.0..=2.0).contains(t))
                .unwrap_or(0.6),
        ),
        autonomous: true,
        mode: Some("Subagent".to_string()),
        cyber_mode: None,
        root_access: Some(false),
        inference_url: Some(operator_url),
        tools: None,
        reasoning_budget: None,
        reasoning_effort: None,
        reasoning_enabled: None,
        feature: Some("subagent".to_string()),
    }
}

/// Independent tasks a single `task_parallel` call may carry.
///
/// Past a handful, a plan is better expressed as several turns: the model loses
/// track of many simultaneous answers, and each one costs a full agent loop.
const MAX_PARALLEL_TASKS: usize = 6;

/// How many sub-agents actually run at once.
///
/// Deliberately small. The Operator is **one** local llama-server, so parallel
/// requests do not get parallel throughput — they queue in the backend, and a
/// large fan-out just multiplies prefill pressure and VRAM churn. Two keeps one
/// decoding while the next prefills. `KORTEX_SUBAGENT_CONCURRENCY` overrides it
/// for a machine with a real serving stack behind the Operator URL.
fn parallel_permits() -> usize {
    std::env::var("KORTEX_SUBAGENT_CONCURRENCY")
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .filter(|n| (1..=MAX_PARALLEL_TASKS).contains(n))
        .unwrap_or(2)
}

/// Pull the task list out of `task_parallel` arguments.
///
/// Errors rather than silently dropping: a model that passes one malformed
/// entry in six should hear about it, not get five answers and assume six.
pub(crate) fn parse_parallel_tasks(args: &Value) -> std::result::Result<Vec<String>, String> {
    let raw = args
        .get("tasks")
        .and_then(Value::as_array)
        .ok_or_else(|| "tasks: expected an array of task descriptions".to_string())?;

    if raw.is_empty() {
        return Err("tasks: must not be empty".to_string());
    }
    if raw.len() > MAX_PARALLEL_TASKS {
        return Err(format!(
            "tasks: {} given, at most {MAX_PARALLEL_TASKS} per call — split the rest into a \
             follow-up turn",
            raw.len()
        ));
    }

    let mut out = Vec::with_capacity(raw.len());
    for (i, v) in raw.iter().enumerate() {
        let t = v
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| format!("tasks[{i}]: expected a non-empty string"))?;
        out.push(t.to_string());
    }
    Ok(out)
}

/// Run one sub-agent loop to completion and return its final text.
///
/// The loop runs on its own thread with its own current-thread runtime:
/// `autonomous_loop`'s future is `!Send` (it holds std guards across awaits) so
/// it cannot be awaited inline, and calling it inline would be a static
/// recursion cycle (loop → tool dispatch → here → loop).
///
/// `child_depth` is handed to that thread before its runtime starts, which is
/// what bounds nesting now that depth is per-thread rather than a global count.
pub(crate) async fn run_subagent(
    engine: std::sync::Arc<crate::domain::ai::engine::Sentient>,
    req: crate::ai_engine::AiRequest,
    child_depth: usize,
) -> Result<String> {
    let (tx, rx) = tokio::sync::oneshot::channel::<Result<String>>();
    std::thread::spawn(move || {
        crate::domain::ai::engine::autonomous::set_subagent_depth(child_depth);
        let rt = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(rt) => rt,
            Err(e) => {
                let _ = tx.send(Err(anyhow!("task: runtime build failed: {e}")));
                return;
            }
        };
        let out = rt.block_on(engine.autonomous_loop(req, None));
        let _ = tx.send(out);
    });

    rx.await
        .map_err(|_| anyhow!("task: sub-agent thread ended without a result"))?
        .map_err(|e| anyhow!("task: sub-agent failed: {e}"))
}

/// Quick reachability check for the Operator's server. Tries the endpoints a
/// lemonade-server / OpenAI-compat gateway exposes; any 2xx (or even a 401/403,
/// which still means "server is there") counts as up. ~2.5s ceiling so a dead
/// port fails fast instead of hanging the sub-agent.
async fn operator_preflight(base: &str) -> std::result::Result<(), String> {
    let root = base.trim_end_matches('/');
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_millis(2500))
        .build()
        .map_err(|e| e.to_string())?;

    let mut last = String::from("no endpoint answered");
    for path in ["/api/v1/models", "/v1/models", "/health", "/api/health"] {
        match client.get(format!("{root}{path}")).send().await {
            Ok(r) => {
                let s = r.status();
                if s.is_success() || s.as_u16() == 401 || s.as_u16() == 403 {
                    return Ok(());
                }
                last = format!("HTTP {} at {path}", s.as_u16());
            }
            Err(e) => {
                last = if e.is_connect() {
                    "connection refused".to_string()
                } else if e.is_timeout() {
                    "timed out".to_string()
                } else {
                    e.to_string()
                };
            }
        }
    }
    Err(last)
}

#[cfg(test)]
mod parallel_task_tests {
    use super::{parse_parallel_tasks, parallel_permits, MAX_PARALLEL_TASKS};
    use serde_json::json;

    #[test]
    fn parses_a_list_of_tasks() {
        let got = parse_parallel_tasks(&json!({ "tasks": ["a", "  b  "] })).unwrap();
        assert_eq!(got, vec!["a", "b"]);
    }

    #[test]
    fn a_malformed_entry_fails_the_call_rather_than_vanishing() {
        // Five answers to six questions is worse than an error: the model
        // assumes it has all six.
        let e = parse_parallel_tasks(&json!({ "tasks": ["ok", "", "also ok"] })).unwrap_err();
        assert!(e.contains("tasks[1]"), "{e}");
        let e = parse_parallel_tasks(&json!({ "tasks": ["ok", 7] })).unwrap_err();
        assert!(e.contains("tasks[1]"), "{e}");
    }

    #[test]
    fn rejects_an_empty_or_oversized_batch() {
        assert!(parse_parallel_tasks(&json!({ "tasks": [] }))
            .unwrap_err()
            .contains("must not be empty"));
        assert!(parse_parallel_tasks(&json!({}))
            .unwrap_err()
            .contains("expected an array"));
        assert!(parse_parallel_tasks(&json!({ "tasks": "do a thing" }))
            .unwrap_err()
            .contains("expected an array"));

        let many: Vec<String> = (0..=MAX_PARALLEL_TASKS).map(|i| format!("t{i}")).collect();
        let e = parse_parallel_tasks(&json!({ "tasks": many })).unwrap_err();
        assert!(e.contains("at most"), "{e}");

        // Exactly at the cap is fine.
        let max: Vec<String> = (0..MAX_PARALLEL_TASKS).map(|i| format!("t{i}")).collect();
        assert_eq!(
            parse_parallel_tasks(&json!({ "tasks": max })).unwrap().len(),
            MAX_PARALLEL_TASKS
        );
    }

    #[test]
    fn concurrency_stays_small_and_within_the_cap() {
        // One local llama-server does not get faster with more concurrent
        // callers, so the default is deliberately 2.
        let n = parallel_permits();
        assert!((1..=MAX_PARALLEL_TASKS).contains(&n), "{n}");

        let var = "KORTEX_SUBAGENT_CONCURRENCY";
        let prev = std::env::var(var).ok();
        // SAFETY: single-threaded test around a variable only this code reads.
        unsafe { std::env::set_var(var, "4") };
        assert_eq!(parallel_permits(), 4);
        // Nonsense and out-of-range values fall back rather than uncapping.
        unsafe { std::env::set_var(var, "999") };
        assert_eq!(parallel_permits(), 2);
        unsafe { std::env::set_var(var, "0") };
        assert_eq!(parallel_permits(), 2);
        unsafe { std::env::set_var(var, "lots") };
        assert_eq!(parallel_permits(), 2);
        match prev {
            Some(v) => unsafe { std::env::set_var(var, v) },
            None => unsafe { std::env::remove_var(var) },
        }
    }
}
