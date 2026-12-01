# Agent loop (`crates/engine/src/domain/ai/engine`)

`Sentient::autonomous_loop` (`autonomous.rs`, ~40 lines) only sequences phases. All shared mutable
state lives in `agent_loop::LoopState` (`state.rs`); per-tool-call state in `ToolRun`, per-stream
counters in `StreamStats`, system-prompt strings in `PromptParts`. Phases are `impl Sentient`
methods taking `&mut LoopState` and returning `Flow` (`Next | Continue | Break | Done(String)`),
applied by the `step!` / `sub!` / `early!` macros in `agent_loop/mod.rs`.

## Run setup (once) — `phases::begin_run`, `phases::prepare_run`
| Phase | Module | Reads | Writes |
|---|---|---|---|
| begin_run: Lemonade model resolve, cache reset, `Completion` bypass | `phases` | req | request_id, req.model |
| classify_request, offload/connectivity preflight | `setup` | req | is_local_provider, is_ultra_small, is_social_turn, task_desc, offload_stall_hint |
| context: project listing, memory files, brain, knowledge briefs, recall | `context` | root, flags | project_path/name, files_list, project_memory |
| AIM/Kortex: prune stale index, codebase map (local) or gist (cloud) | `aim` | flags, memory store | aim_indexed_files, project_memory |
| explore_context (FastContext subagent), merge_history (slash cmds, session restore, trim) | `context`, `slash` | req.messages | messages |
| tool selection: load, MCP + security augment, local trimming | `toolset` | req.tools, flags | tools, mcp_tools, is_small_model |
| system prompt: template, rules/workflows, mode text, repo map, volatility guard | `prompt` + `PromptParts` | flags, project_memory | messages (system) |
| plan_run / detect_intent / init_* | `plan` | req.mode, last user text | mode_str, is_chat_mode, is_persistent_mode, max_iterations (auto-YOLO), prompt_demands_action, counters |

## Per iteration (`for iteration in 0..max_iterations`)
1. **Loop control**: `within_budget` (RSS circuit breaker, `break`), `begin_step` (planner state,
   Hades harness, stop signal), `phase_wrap` (compress context into `.aim`).
2. **Context + route** (`turn`, `route`): strip stale directives, tool/zero-grep nudges, phase thinking
   prompts, reflection every 5th iteration; `select_route` (advisor on iteration 0) sets
   active_provider/model; tool-result budget, compat flag, PLAN directive, telemetry.
3. **Prompt assembly** (`fit`, `openai`, `anthropic`): system blocks, context fit, provider payload
   -> `payload`. Then `payload` module: reasoning, local tool adaptation, tool injection, forced `tool_choice`.
4. **Model call** (`call`): `resolve_target`, `build_request`, `send_request` (retries, :8001 and :1536
   fallbacks, advisor fallback), `check_status` (404 retry, overflow trim, tool-less retry),
   `check_json_error`.
5. **Streaming** (`stream`, `parse_stream`, `finish_stream`): inter-token watchdog, degenerate-stream
   cut, per-format delta parsers (OpenAI, native /api, Anthropic), empty-stream error, thinking
   extraction. Writes full_content, reasoning_buf, native_tool_calls, stream_stalled, best_response.
6. **Tool-call parsing** (`parse`): assistant message recorded, MD-JSON / auto-apply fallback parsers,
   task-plan detection. Writes messages, chat_message.tool_calls.
7. **Tool dispatch** (`tools`, `tool_exec`), per call in a `ToolRun`: announce, normalize (aliases,
   path fix, arg renames, shell-grep/file-write intercepts), pre-check, fingerprint (stuck detection),
   edit snapshot, execute (hooks, permission gate, prefetch, zero-grep guard), shadow-patch auto-apply,
   proposal queue, LSP/cargo diagnostics, result message + `notify_user` pause, edit tracking.
8. **Observation / verification** (`observe`, `control`), text-only turns: refusal reframe,
   Planning/knowledge exits, AWAITING_APPROVAL pause, verify gate (`cargo check` / typecheck, max 3 tries),
   completion keyword rules, stuck/nudge messages, outcome memory, no-tool recovery, stall guard,
   YOLO nudge, `finalize_answer` (grounding via `reliability::finalize`).

## Stop conditions
Iteration ceiling (`finish_without_answer` returns the last assistant text), memory breaker, stop signal
(`Execution stopped by user.`), `PAUSED:` on blocked `notify_user`, provider errors, 3 no-tool turns,
2 empty turns, Planning/small-model knowledge turn, conversational answer without action intent.

## Helpers
`guards` (truncate_bytes, degenerate/symbol-collapse detectors), `subagent` (per-thread depth),
`domain_tools` (keyword allowlists), `slash` (slash commands). Tests: `loop_tests.rs` drives the loop
against a scripted SSE server (plain answer, tool call, tool error, iteration budget).
