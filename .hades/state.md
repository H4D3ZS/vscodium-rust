# Mission State
- **Status:** Active
- **Context:** vscodium-rust, branch `feat/isentinel-mobhunt`. User priority = native Rust gpui stack (`src-native/`); TS frontend secondary. Long-term mission: full parity of the in-house Monaco engine with VS Code's Monaco. Locked scope: **Full M1** + **M2 stateful incremental lexer**. User directive (2026-09-24): "finish all of it until milestone itself is completed" → native-stack clean-up campaign SHIPPED (four passes; 185 lib tests pass as of 2026-09-26).

## Clean-up campaign (2026-09-24, all shipped)
### Test runner FIXED (was rustc stack overflow on --test)
- Root cause: `use super::*;` in test modules glob-imported deeply-nested `render` fns (`impl IntoElement` opaque types) into the test-typecheck context; the crate sat at the rustc stack limit. Fix: crate split into lib (`src/lib.rs` re-exporting `app.rs`, was `main.rs`) + thin bin, and all 42 `use super::*;` test-module imports replaced with explicit `use super::{...}`; dead `use core::prelude::v1::test;` removed. `cargo test` = **170 passed**.
- Latent bugs fixed on the way: `WorkspaceSession` initializer missing `workspace_root`; `load_session_from` never restored `bottom_panel_height` (real bug); stale expectations in inference_health + state resizing tests; test hygiene via `HadesNativeState.session_dir` override (tests no longer write `~/.vscodium-rust/session.json`).

### LSP completions wired (was NOT in tree despite notes)
- Async IntelliSense on keystrokes: `HadesAppView::maybe_trigger_completions_async` — generation counter + in-flight coalescing + cursor-position guard; worker thread runs `LanguageServiceRegistry::get_completions` (clone). Triggers: `.`, `::`, alnum word>=2, backspace re-trigger.
- `CompletionItem` gained `replace_start` (LSP textEdit.range parsed in client.rs) + `docs` + `source`; accept path replaces typed prefix via `apply_text_edits` (range or word-start fallback); popup shows source-group headers + docs pane.
- Completion struct fields `docs`/`source` = "LSP"/"Extensions"/"Snippets"/"Built-in".

### M2 stateful tokenizer IMPLEMENTED (was NOT in tree)
- `tokenizer.rs`: `LexerState` (`Normal`/`BlockComment`/`RawString(u8)`/`Template`/`TripleString{quote}`/`MarkdownFence(u8)` fence-lang index into FENCE_LANGS) + `tokenize_line_with_state`; multi-line `/* */`, Rust raw strings, TS/JS templates, Py/TOML triple quotes, md fences (content tokenized with declared lang); fully char-safe (no byte/char mixing).
- `OpenTab.line_states` (entering state per line) + stateful `refresh_line_tokens` + incremental `resync_tokens_from` (stable-point break) in `sync_from_model` (pub now); direct-set sites (completion accept, ghost accept) use it.
- Tests: tokenizer multi-line (6) + OpenTab state-sync (3).

### Undo/redo fixed
- `backspace`/`insert_text`-selection/`delete()` now record `deleted_text` (undo could NOT restore deletions before); `delete()` records history at all; backspace-run coalescing in `history.rs` (merge consecutive single-char deletes); multibyte slice bug in `apply_text_edits` fixed.

### Arch debt cleared (native)
- Single source of truth for SCM: `HadesAppView.scm` removed; all consumers (`app.rs`, `events.rs`-deleted, `panels/scm.rs`, `git_graph.rs`, `diff_viewer.rs`, `commands/actions.rs`) now use `state.scm` (fixes stale terminal-branch label).
- `diff_viewer::open_diff` split into `compute_diff` (blocking, off-thread via `cx.background_executor`) + `apply_computed`; async call sites in commands + panel.
- `test_explorer::discover_tests` off-thread (`apply_suites` on UI).
- VectorSearch embeddings: already threaded (no change needed).

### Dead code REMOVED (was "leave"; user opted to finish everything)
- `src-native/src/events.rs` deleted (241 lines, zero callers); `find_auxiliary` removed; `proxy_replay_edited` removed. Zero warnings.

### Gutter change decorations
- `OpenTab.saved_lines` baseline (set at open/save) + 3px blue (modified) / green (added) bars in the line-number gutter.

### Verified already-present (stale-note artifacts, no work needed)
- Sticky scroll headers, indent guides w/ active-guide highlight, minimap strip + magnifier — all computed fresh at render in view.rs.

## M1 progress
### Phase A — Auto-close pairs + type-over + surround (DONE)
- `MonacoModel::insert_typed_char` in model.rs: per-cursor type-over of closing chars, surround-selection for quotes/brackets, auto-close brackets/quotes, single undo transaction, IntelliSense trigger, ghost-text clear.
- Pair-aware `backspace` deletes both `(|)` chars at once. Helpers `pair_close_for` (Rust excludes `'` for lifetimes; backtick only for md/js/ts/bash), `close_pairs`, `should_autoclose`, `matches_pair`.
- Wired via `OpenTab::insert_typed_char` (`state/editor.rs`) and the single-char literal arm in `main.rs` key handler. Tests added (auto-close bracket, surround, type-over, rust no-apostrophe, backspace pair-delete, no-autoclose-before-word).

### Phase B — Folding engine rewrite (DONE)
- `folding.rs` rewritten: `compute_from_lines(lines, language)` — brace-based for C-like langs, `#region`/`#endregion` markers (any comment style), indent-based folds for python/yaml/markdown/toml/plaintext/bash. Fold state preserved across recompute. `fold_all`, `unfold_all`, `fold_level(depth)`, `range_depths`, `merge_ranges`.
- `model.rs` gained `recompute_folding()` (replaces 8 inline call sites); `MonacoModel::new` passes its language; `sticky_scroll.rs` tests updated to the new signature.

### Phase C — Editing command set (DONE)
- Engine methods in `model.rs`: `selection_line_range` (end-at-col-0 excludes final row), `commit_bulk_lines` (single undoable whole-buffer op + cursor clamping + fold/ghost refresh), `move_lines_up/down`, `duplicate_line`, `delete_line`, `insert_line(above)` (indent-preserving), `indent_selected_lines`/`outdent_selected_lines` (with cursor col shift tracking), `smart_home` (toggle 0 ↔ first non-ws), `move_end`, camel-aware `move_word_left/right` (helpers `char_class`, `word_left_col`, `word_right_col`), `expand_selection`/`shrink_selection` (word → lines → doc stack via `selection_history`), `join_lines`.
- `OpenTab` proxies added (`state/editor.rs`) incl. `toggle_fold_at_cursor`, `fold_all`, `unfold_all`; `move_left/right/up/down` now take `select: bool` (callers updated).
- Key bindings (`main.rs` editor block, before the literal-char arm): Ctrl+Enter / Ctrl+Shift+Enter insert line below/above; Ctrl+Shift+K delete line; Ctrl+Shift+J join lines; Ctrl+[ / Ctrl+] outdent/indent lines; Ctrl+Shift+[ (key `{`) / Ctrl+Shift+] (key `}`) toggle fold at cursor; Ctrl+Left/Right word nav (Shift adds selection); Ctrl+Space `quick_trigger_completions`; Alt+Up/Down move line; Alt+Shift+Down duplicate line; Alt+Shift+Left/Right shrink/expand selection. Shift+arrows select; Tab with non-empty selection indents, Shift+Tab outdents; Home/End = smart home/line end.
- Command palette: `editor.foldAll`, `editor.unfoldAll`, `editor.joinLines` registered (`commands/actions.rs`).

### Phase D — LSP completions for every language (DONE, then re-wired this session)
- Per-language built-ins via `CompletionState::lang_insert(language)`; fuzzy ranking; LSP + ext-host + snippets merged with `docs`/`source`; async wiring now via `maybe_trigger_completions_async` (see clean-up campaign above).

## M2 — Stateful incremental tokenizer (SHIPPED this session; see clean-up campaign)

## Earlier session fixes (all compile via `cargo check src-native`)
1. **Click-to-caret** — `editor/view.rs` `on_mouse_down`: column from window-space x via `editor_char_width`, split-aware `editor_content_origin_x`, clamped; alt multi-cursor kept.
2. **PTY pending leak** — `terminal_pty.rs`: reader thread pushed to an unread `Arc<Mutex<String>>`; removed.
3. **Font-zoom no-op** — char advance 8.4→`char_w`, line metrics→`line_h`, gutter+5 popup anchors take `font_size`; magnifier/sticky fixed. Identical at 14px.
4. **Blocking VSX network/fs** — `vsx/manager.rs` search/install/uninstall moved to threads via `crate::run_vsx_async` (main.rs); clones `VsxManager`, apply on UI thread.
5. **Blocking SCM git** — 12 listeners in `panels/scm.rs` via `crate::run_scm_async`. Note: state/app scm divergence FIXED this session (single `state.scm`).
6. **Blocking search walk** — `panels/search.rs` `execute_search` via `crate::run_search_async`.

## Known issues (report)
- Worker dropped at window close → synthetic error toast. Harmless.
- Backend/frontend/scripts audit backlog untouched (user scope: native only).

## BYOK routing fix (2026-09-24, "agentic local ai uses local model instead of my pasted key")
User complaint: pasted a cloud API key via BYOK, but requests still used the local model; models were hardcoded "every damn time" instead of discovered from the provider.
Diagnosis (native stack): keys were stored fine and the backend already had live `Sentient::list_models(provider)` for every keyed provider (anthropic/openai/google/deepseek/modelscope + more, reading the SAME `%APPDATA%\vscodium-rust\api_keys.json`). The native app was the broken half:
1. `resolve_ai_provider_and_url` routed by NAME PATTERNS — anything unrecognized silently fell through to the LOCAL backend (default `ai_inference_backend = "kortex"` → `127.0.0.1:8001`).
2. The model picker (`agent_chat.rs`) was a frozen hardcoded array ("Claude 3.5 Sonnet", "Gemini 1.5 Pro", "GPT-4o"…).
3. `resolve_ai_model_id` rewrote picked names into stale hardcoded ids.
Fix (all native):
- `agent_model_provider: Option<String>` — provider recorded explicitly when picking from a live listing; `resolve_ai_provider_and_url` trusts it FIRST (never guesses, never falls back to local for a chosen cloud provider).
- `set_cloud_agent_model(model, provider)` — cloud ids pass through VERBATIM (no rewriting table); `set_agent_model` (local) clears the override.
- `byok_models: HashMap<provider, Vec<String>>` + `HadesAppView::refresh_byok_models` — background thread runs `engine.list_models` for every keyed provider; picker now renders LIVE listings per provider (25 shown + "+N more", loading states, fetch errors surfaced in red). Triggered on picker open + API-key paste/remove in Settings.
- Tests: `test_cloud_model_routing_explicit_provider` (explicit provider overrides the kortex/lemonade local default), `test_keyed_cloud_providers`. 174 tests pass.

## Audit findings — RESOLVED (2026-09-24, "complete all of it" session)

### Native parity follow-up ("make sure all of it is native")
The TS fixes were mirrored into the native gpui app where an equivalent existed:
- **Agent thread close**: native had the same class of bug — inline removal in agent_studio.rs mis-shifted `active_thread_idx` when closing a thread before the active one, and closing the active thread left `chat_messages` showing the DELETED thread's content (bled into the next conversation). Fixed via `HadesNativeState::close_agent_thread(idx)` (index shift + transcript resync + last-thread reset); UI listener now calls it. Test: `test_close_agent_thread_bookkeeping`.
- **Auto-save**: native had NO auto-save at all and the Settings "Auto Save" row was a hardcoded "Off" mock (non-functional UI). Implemented natively: `AutoSaveMode` enum (Off/AfterDelay, serde-persisted in `EditorPreferences.auto_save`), a real click-to-cycle settings control, and `HadesAppView::poll_auto_save` in the adaptive tick loop (quiet save ~1s after first-dirty, status-bar notice, no toast, no format-on-save so bursts never rewrite under the caret). Test: `test_auto_save_mode_cycle_and_prefs`.
- **Root-access toggle**: verified `root_access` is a DEAD field in the backend — constructed everywhere (`AiRequest.root_access`), never read/enforced anywhere. Native sends `None` (equivalent to every other caller). The TS store fix stands; nothing to wire natively until the backend actually enforces the flag.
### Native (all shipped)
- Duplicated editor engines: `domain/` had 5 dead modules (`agent`, `debug`, `editor`, `scm`, `settings`) — deleted; live modules are `canvas`, `layout`, `terminal`.
- Search churn: `panels/search.rs` was a BLOCKING full-tree walk fired per keystroke/backspace/toggle. Split into `compute_search`/`apply_search_results`; UI sites go through `HadesAppView::run_workspace_search` (background executor + `search_gen` generation guard; empty query clears synchronously). Replace-all stays sync (explicit one-shot user action).
### Backend src-tauri (all shipped; 670 tests pass)
- UTF-8 slice panics: `truncate_bytes` helper added; fixed autonomous.rs memory-file 3000-cap, project_memory 3000-cap, tool-desc 80-cap, task-outcome 600-cap, plus telemetry_pipeline 4096-cap. (`sse [6..]`/`cmd[1..]` sites are ASCII-prefix-guarded — safe.)
- Cleartext `ai_chat.log`: all 8 write sites removed (full requests/SSE/tool args no longer hit disk); stdout diagnostics kept; the SSE-line counter was load-bearing for stall/empty-stream detection — kept as `sse_lines_seen` (now counts all lines).
- Unbounded `tokio::spawn`: per-file-write auto-learn now bounded by `AUTO_LEARN_PERMITS` semaphore(4), try_acquire (drops best-effort work under bursts).
- Duplicate sentinel command block removed (2nd registration, lines ~1348-1388); ALSO found+removed duplicate `extensions_commands` registrations (install/uninstall/get_installed/get_running + ext_host trio) — `invoke_handler` now has zero duplicate commands.
- Fake web-chat bridges: entire dead `infrastructure/browser_actuation/` module deleted (claude/gemini/chatgpt bridges + 2 orphaned manager/controller files; zero callers; `send_prompt` ignored its prompt and returned hardcoded "Response received").
### Frontend TS (all shipped; 132 vitest + tsc pass)
- `agentMessagesSlice.closeAgentThread`: removed the single-thread special case that wiped the last thread's transcript instead of removing it; general path handles all cases.
- Stale auto-save: Editor.tsx fired a 1s save timer on EVERY edit regardless of the `auto_save` setting (default 'off'). Now gated on `afterDelay`; setting persists via `localStorage` (`settings.autoSave`); `get_settings` merge preserves client-side keys (backend Settings only carries theme/font_size).
- Root-access toggle: `setAgentRootAccess` ignored its argument and always set `true` — fixed; both AI request sites (`agent.ts` ai_chat, `agentToolsSlice` ai_chat_oneshot) now send `root_access` from the store instead of hardcoded `true`.
### Scripts (all shipped)
- `qwen-tts-server.py` (root + saas copy): now binds `127.0.0.1` instead of `""` (was exposed to the LAN with no auth).
- `tss_proxy.py`: TLS verification restored (was `CERT_NONE` + `check_hostname=False` toward gs.apple.com — MITM-vulnerable signing path).
- `scripts/ml/*.py`: all 5 `torch.load` calls flipped to `weights_only=True` (checkpoints are tensors+primitives — safe).
- `test_ssh.py`: creds now env-overridable via `SSH_TEST_CREDS` (host/port too); the well-known iOS defaults remain as documented fallbacks for the local iproxy target.

## Notes
- Crate layout changed: `src-native/src/main.rs` is now a thin bin calling `vscodium_rust::app_main()`; the app lives in `src-native/src/app.rs` behind `src-native/src/lib.rs` (`#![recursion_limit = "4096"]` + `mod app; pub use app::*;`). Tests run on the lib target.
- Working tree has LF→CRLF churn from `.gitattributes` change — ignore.
- Do not commit unless asked.

## Fake/Mock UI Removal (2026-09-24, "i want them real" session)

Every settings control that only showed a toast, a hardcoded label, or a no-op click was either wired to real state/persistence/enforcement or removed. Scope: `src-native/src/panels/settings.rs`, `src-native/src/state/mod.rs`, `src-native/src/app.rs`. Native build clean; 177 native tests pass (3 new).

### New real settings (persisted in `EditorPreferences` / `~/.vscodium-rust/settings.json`)
- `agent_temperature: f32` (0.2 default) — sent on every `AiRequest.temperature` (replaces the hardcoded chat/agent 0.7/0.2 split).
- `agent_reasoning_budget: u32` (4096 default) — sent on `AiRequest.reasoning_budget`; the old "Max Output Tokens" pill is now a real Reasoning Budget control.
- `block_outbound_network: bool` — enforced in `resolve_ai_provider_and_url` (forces kortex :8001 / lemonade :13305, overriding explicit BYOK providers) and gates `refresh_byok_models`.
- `require_plan_approval: bool` — injects a system directive into autonomous `engine_messages` requiring user sign-off on `implementation_plan.md` before edits.
- `apex_engine_models: HashMap<String,String>` — per-engine APEX overrides; pushed to the live `ApexOrchestrator` via async `set_engine_model` (thread + current-thread tokio runtime).

### Removed (no real backing)
- "Voice & TTS" nav item + section (no TTS consumer exists in the native shell).
- "FlashAttention 2 / vLLM PagedAttention", "Auto-Approve... " kept, but removed: fake FCC "Upstream Provider Fallback" pills, Enterprise "Single Sign-On (SAML/OIDC)", Account "Pro Active" subscription pill.
- Fake "Auto-Downgrade" button now has a real handler; fake static `render_engine_input_placeholder` inputs replaced by real per-engine model pills.

### Rewired to real data
- **Model Selection**: shows `state.agent_model` (opens the live picker) and `inference_health.active_model_name()`; removed the four frozen model-name pills.
- **Lemonade**: real backend identity, `vram_used_mb`/`vram_total_mb`, and connection status from `inference_health`.
- **FCC**: endpoint now reads the real port (`FCC_PORT` env, default 8082 — was a hardcoded 8080).
- **Permissions / Enterprise**: the same real `block_outbound_network` flag, framed for both audiences.
- **Skill Store**: lists real workspace workflows (`.agents/workflows` + `.agent/workflows`); clicking prefills the agent composer with `/<name>`.
- **Specs & Workflow**: real plan-approval toggle.
- **Chat & Agent**: real Temperature + Reasoning Budget pills.
- **Vector Index** (was fake ANE): real `IndexStats` (files/chunks/symbols/size/last-built) + a real "Re-index now" that calls `VectorIndexer::index_codebase`.
- **Kortex**: real embedding model (`Qwen3-Embedding-0.6B-GGUF`, 1024-dim; values mirrored from the `pub(crate)` embeddings module), endpoint, and real `.aim` persisted-turn count.
- **Memory (.aim)**: real per-file listing with delete, plus a real `purge_conversation_cache()` (deletes `.aim/*.aim`, clears threads) — also wired to Privacy "Purge Cache".
- **Steering & Rules**: real `.agents/rules` / `.agent/rules` / `.cursor/rules` scan.
- **Hooks & Lifecycle**: real `agent_hooks` list with enable/disable/delete.
- **Language Servers**: real `LspManager.detected_servers` + running-client count.
- **MCP & Tools**: real `mcp_store.installed_servers` + `enabled_server_count()`, with real enable/disable.
- **Platform Status**: real OS/arch/renderer/terminal/app-version (was hardcoded Windows 11 / D3D12 / rustc 1.84).
- **Module Installer** -> truthful "Built-in Modules" list (no fake Install buttons).
- **Appearance**: font stack corrected to the actual `Cascadia Code, Consolas, monospace`; renderer row now says "gpui native renderer" (dropped the fabricated D3D12/120 FPS claim).

### Tests added
`test_block_outbound_network_forces_local_backend`, `test_purge_conversation_cache_removes_aim_and_clears_threads`, `test_workspace_workflows_and_rules_scan`.

### Follow-up: Inference Health was still partly fabricated
The earlier pass claimed `inference_health` was real, but only `status`/`latency`/`models` were overwritten by the 2s probe. Fixed:
- `InferenceHealthState::default()` no longer seeds fake data (was `Connected` + 5 invented GGUF models + 12480/16384 MB + 58.4 tps + 28.4% KV). Now: `Checking`, empty models, zero metrics, `None` latency/throughput.
- The probe (`app.rs` `_model_poll_task`) now also sets `vram_total_mb` from `gpu_offload::detect_vram_gb()`, real `backend` identity (Kortex vs Lemonade), and `vram_used_mb` from the active model's real file size (`apply_fetched_models`). Disconnect clears stale models/latency/VRAM instead of showing dead-server data.
- Dashboard renders unknown latency/throughput as `—` and unknown VRAM as `not detected` instead of `0 ms` / `0.0 tokens/s`.
- Settings header chip replaced the fabricated `Direct3D 12 · 120 FPS` with the live backend + probe status. The static `● Ready (Lemonade :13305)` card in Models & API Keys is now the real `inference_health` status; the Lemonade section shows `VRAM unknown` when undetected.
- Tests updated: `test_inference_health_defaults`, `test_inference_health_select_model`. Still 177 native tests pass.

## Fake/Mock UI Removal, second pass (2026-09-24, continued)

Same policy: every fabricated panel/seed either wired to real state or stripped to an honest empty state. `cargo check` clean; 177 native tests pass.

### Panels stripped / made real
- `panels/output.rs`: empty `channel_buffers` default (removed seeded "Direct3D 12 Engine" channel + log lines, "120Hz" token).
- `panels/jobs.rs`: empty jobs default; removed fake "New Job" button ("Cargo Build Incremental").
- `panels/vision.rs`: removed fake "Capture Viewport Snapshot" (no native screen capture); kept real "Send to Chat"; copy now describes focused-editor-file grounding; fabricated resource profile replaced with grounding profile.
- `panels/debug_console.rs`: empty default; evaluator only handles `help`/`clear`/integer math, else reports "(no debug adapter attached)".
- `panels/pytorch_studio.rs`: full rewrite to honest empty state (no CUDA/epoch/loss/VRAM telemetry).
- `panels/test_explorer.rs`: empty default; Run buttons now launch real `cargo test` in the integrated terminal (no fabricated results).
- `panels/ports.rs`: empty forwarded-ports default; removed fabricated netstat fallback and fake "+ Forward Port" control (real `netstat` scan retained).
- `panels/extensions.rs`: removed hardcoded MCP/hermes arrays; MCP wired to `mcp_store.installed_servers`, skills to `workspace_workflows()`; marketplace empty state.
- `editor/engine/vsx/manager.rs`: no seeded featured extensions (real Open VSX search retained).
- `panels/mcp_store.rs`: IO-free default; real `config_file_path()` (`~/.vscodium-rust/mcp_config.json`), `load_from_disk()`, `save_raw_json_to()`; wired at state init.
- `panels/kortex.rs`: header badge + status reflect real `kortex_server_running`; "Vector Latency" tile -> "Index Status"; "Re-Index Workspace" -> real Start/Stop Kortex Server (`toggle_kortex_server`, port 8001); three fabricated "ACTIVE SERVICE PROCESSES" cards (:1536/:1537/:1538, "94.2% token reuse") replaced with a single honest Kortex-server card + no-index note.

### Status bar / state seeds
- `ui/status_bar.rs`: workspace name from `workspace_root`; git branch from real `state.scm.branch`; token budget estimated from real `chat_messages` against the active model's real `context_length`; EOL detected from the active buffer; removed dead "Sign in" and fake "Devices" toast; remote/sync toasts now honest.
- `panels/scm.rs`: `ScmState::default` branch/branches empty (no "main" seed); `refresh()` keeps empty when not a git repo and shows "(detached)" for detached HEAD.
- `state/mod.rs`: `scm.refresh()` runs at init when a workspace is open; removed seeded welcome terminal block (fake `duration_ms`/exit code/branch) and fake Windows-version terminal banner; added `cursorrules_exists()` + real `save_global_rules()`.
- `panels/rules.rs`: badge reflects whether `.cursorrules` exists; "Sync to Disk" now writes `.cursorrules` for real with success/error toasts.
- Marketing mislabels fixed: `domain/terminal.rs` banner, `ui/welcome.rs` ("Direct3D 12 Windows ConPTY" -> "Native PTY · Windows ConPTY"), `ui/activity_bar.rs` toast, `editor/view.rs` ("Monaco Engine" -> "GPUI Native Engine"), `panels/specs.rs` placeholder.

### Commands / toasts / debug (third batch)
- `commands/actions.rs`: removed the two fabricated-thought commands (`workbench.action.ai.toggleThoughtHud`, `workbench.action.ai.simulateThought`); replaced with a real `workbench.action.ai.clearThoughtHud` (calls `clear_thought()`).
- `app.rs`: F10/F11 now guard on `debug.adapter_attached` like F5, emitting "no adapter attached" warnings instead of claiming a step happened.
- `ui/activity_bar.rs`: account toast is honest ("No account signed in"); `ui/workspace.rs` refresh toast says "connected devices" (not "device mirror"); `panels/agent_studio.rs` "Spawn" toast says "Created new conversation thread"; `state/mod.rs` Kortex start toast no longer claims a hardcoded "AMD GPU".

## Fake/Mock UI Removal, third pass (2026-09-25)
### Real text capture (replaces dead filter boxes)
- `state/mod.rs`: `TextFieldCapture` enum (`None`, `KeybindingsFilter`, `BrowserUrl`, `OutlineFilter`, `ProblemsFilter`) + `text_capture` field + `pub fn handle_text_capture(&mut self, key, ctrl, shift, alt) -> bool` (Esc/Tab release, Enter releases and for `BrowserUrl` navigates with a "Enter a URL first" warning, Backspace, Space, named-key tokens for comma/period/slash/backslash/minus/equal/semicolon/quote, Ctrl/Alt become `+` for the filter fields).
- `app.rs`: single `handle_text_capture` gate at the top of `handle_key_event`.
- `panels/keybindings.rs`, `panels/browser.rs`, `panels/outline.rs`, `panels/problems.rs`: search/URL boxes are click-to-focus, show a focus border plus hint text, and have a working clear (X) button.

### Canvases
- `state/mod.rs`: `create_canvas()` writes a real starter `.agent/canvases/canvas-<millis>.canvas.json` (title "Untitled canvas", one Markdown block).
- `panels/canvases.rs`: "New" creates + opens the canvas with success/error toasts; "Refresh" diffs canvas ids before/after and reports "N added, M removed" or "No canvas changes on disk"; empty state added; fake "LIVE" badge replaced with a muted "JSON" label; "Export Spec" writes `.spec.json` and reports write failures.

### Keybindings panel
- Now generated from `CommandRegistry::new().all()` (56 real commands) with categories derived from the items. Panel is read-only: removed the invented 500-line catalog, `KeybindingSource` enum, `when`/`default_key`/`source` columns, inline modifier editor, `custom_overrides`, Edit/Unbind/Reset buttons and the "Modified" badge. Header shows `{bound}/{total} bound` and the note "Read-only: shortcuts come from the command registry"; columns are COMMAND | KEYBINDING | CATEGORY | COMMAND ID; unbound commands labelled honestly. Category palette covers the real categories (Editor, File, View, Navigation, Selection, Terminal, Debug, AI/Agent/MCP, Markdown, Diff, Git, Security, Tasks, Preferences). Tests rewritten for registry parity; `panels/mod.rs` re-export updated.

### Security (apex)
- Removed the synthetic Frida findings block entirely; kept real PoC script generation into `pocs/` plus `run_frida_scan_background`, and report honest console lines: "script queued for {target}; results arrive from the live scan" / "not run: no Frida device session".
- `src-tauri/src/domain/mobhunt/models.rs` + `mod.rs`: `ScanReport.files_scanned = code_paths.len() + special_paths.len()`; the audit-finished line now reports the real file count.
- `render_overview_tab` rewritten from real state only: Workspace (open/no folder + real path), Kortex Inference Server (Listening/Stopped on `kortex_server_running`, 127.0.0.1:8001), Agent Tool Permission Gate (`agent_auto_approve_terminal`, `agent_auto_approve_file_write`, `require_plan_approval`), Vector Indexing ("Not wired").
- Removed the fake "Decrypted Bundle Container Path" finding; screenshot success/failure now derives from `captured_in_memory`; "Export H1 Report" renamed "Save H1 Report" and really writes `<workspace>/reports/h1-<slug>.md`; "Inject Hook" renamed "Run Hook" and calls the new `run_frida_script_background(target, preset_name, script)` which spawns `frida -U -f <target> -l <tmp script>`, streams stdout/stderr to the console and reports exit status.

### Mobile / emulator
- Honest iPhone empty state (no fabricated usbmuxd/USB/lockdownd rows).
- `state/mod.rs`: `android_avds`, `android_avds_loaded`, `selected_avd` + `refresh_android_avds()` (runs `emulator -list-avds`, validates the selection).
- `panels/mobile.rs`: toolbar driven by real AVD list (chip cycles AVDs, Launch uses `selected_avd` and warns when empty, Refresh reloads AVDs and adb devices, Stop only when an emulator is connected, status pill counts real `emulator-*` devices); chassis shows the real host clock, "adb"/"no device", "Emulator attached"/"No emulator attached" and the note "Screen mirroring is not wired; use adb screencap from the terminal"; hardware buttons send real keyevents (Power 26, Vol+ 24, Vol- 25, Back 4) and Capture writes `adb-screenshot.png` from `adb exec-out screencap -p`; "Run vphone-doctor" checks the script exists, "Refresh Paths" became "Re-check Paths", dead "Install Shims" removed.

### Titlebar / menus / selection
- `ui/titlebar.rs`: dead "Selection", "Go", "Run" and "Help" menus wired up (Selection = Copy/Cut/Select All, Go = Quick Open, Run = Start Debugging / Run Task / Clear & Kill Terminal, Help = command palette). Quick-open pill now shows the real workspace folder name (or "No folder opened") instead of a hardcoded "vscodium-rust".
- `ui/context_menu.rs`: `"Close All Tabs"` now maps to the same handler as "Close All"; added real "Copy" (clipboard), "Cut" (clipboard + delete selection), "Select All", "Start Debugging" and "Run Task" actions.
- `state/editor.rs`: `OpenTab::selected_text()` and `OpenTab::cut_selection()` (multi-cursor aware, marks the tab dirty); `state/mod.rs` wrappers `selected_text`, `cut_selection`, `select_all`; 4 new tests cover single-line, multi-line, select-all cut and the no-selection case.
- `panels/logcat.rs`: honest empty state (waiting for output / no adb devices / no lines match the filter).
- `panels/markdown_preview.rs`: "Untitled.md" placeholder replaced with "No file open".


## Fake/Mock UI Removal, fourth pass (2026-09-26)
85 of 85 lib tests green at the end of this pass — 185 total, 3 new since pass three
(cut undoability, cut-no-selection, startup preference round-trip). `cargo check`
(lib + tests) clean, zero warnings.

### Verify / sew up loose ends from pass three
- `ui/context_menu.rs` "Cut" now actually writes the removed text to the clipboard
  (pass three only deleted it) and still warns when nothing is selected.
- `state/editor.rs` `OpenTab::cut_selection` now delegates to the new
  `EditorModel::delete_selection` (multi-cursor, single undoable transaction) instead
  of bypassing history, so Cut participates in undo. Two new tests: cut is undoable,
  and cut with no selection is a no-op that leaves the tab clean.

### Fourth-pass batch (audit of ~40 findings)
- `panels/vector_search.rs`: result rows now really open the file
  (`view.open_file`) and jump `cursor_row`/`scroll_to`/`model.set_cursor` to
  `start_line - 1`, focus the editor, and set the status message — previously the
  rows looked clickable but had no handler.
- `ui/toast.rs`: the toast close X now really dismisses (`toast_manager.dismiss`);
  `render_toast_overlay` gained `cx` and `ui/workspace.rs` passes it.
- `ui/markdown.rs`: copied dead controls removed — code-block "Apply" dropped,
  "Copy" now writes the fenced code to the clipboard; `[links](url)` were rendered
  with `cursor_pointer` + underline but had no handler, so they now open the URL in
  the in-app browser (`browser.navigate`) and switch to the External Browser tab.
  `render_markdown`/`render_code_block`/`render_heading`/`render_blockquote`/
  `render_list_item`/`render_inline_text` thread `cx`; `agent_chat.rs` call sites
  updated.
- `panels/extensions.rs`: the static green "Open VSX Live" chip replaced with an
  honest status chip ("Searching…" / `N results for "q"` / `No results for "q"` /
  "Not searched yet") that re-runs a real `search_marketplace` on click, with
  real success/empty/error toasts.
- `panels/kortex.rs`: "Qwen3-0.6B Embeddings" label replaced with the real
  `default_embed_model()` id (`Qwen3-Embedding-0.6B-GGUF`) from
  `domain::indexing::embeddings`.
- `ui/welcome.rs`: the four repetitive feature cards (incl. "42+ tools", "memory under
  90 MB", "Local Qwen 3.8 27B") removed and replaced with a live workspace-status
  strip: Local models (real disk count / "none found on disk"), Extensions (real
  installed count), MCP servers (real `mcp_config.json` count), Workspace skills (real
  workflow count). The "PyTorch ML Studio" action row now opens the real
  `ActivityTab::PyTorchStudio` (it silently opened Settings) and the copy says what the
  panel does. The "Code with AI Agent" description now reports the real local-model
  count instead of a made-up model.
- `ui/welcome.rs` + `state/mod.rs`: the dead "Show welcome page on startup" checkbox is
  now a real persisted preference — new `EditorPreferences.show_welcome_on_startup`
  (`#[serde(default = "default_show_welcome")]`, true), state field, load/save wiring,
  `toggle_welcome_on_startup` (saves), the checkbox is clickable and reflects state
  visually, and `ui/workspace.rs` shows `render_empty_editor` instead of the welcome
  screen when it is off. Added a pure serde round-trip + legacy-default test that does
  NOT touch the real `settings.json` (an earlier version called the persisting toggle
  in-test and flipped the live setting; that version was replaced and the file was
  verified intact after).
- `panels/specs.rs`: the "FEATURE SPECIFICATION PROMPT" fake input is now real
  (`state.specs_prompt` typed via a new key-dispatch block in `app.rs` gated to the
  Specs tab, border/label switch on focus, Enter sends the typed text, Esc clears);
  the primary button sends the typed prompt instead of a hardcoded string and warns
  when empty. Misleading "Scaffold" button renamed "Check Build" (it runs
  `cargo check`). The hardcoded green "Approved" badge replaced with real task counts
  (`No tasks yet` / `x/y done`, yellow until all done).
- `panels/agent_studio.rs`: the static 8-chip PIPELINE list and the "Run full web
  mission" / "invisible_playwright…" block replaced with an honest "Web research
  brief" card (button sends a real prompt; copy states page steps only run while the
  stealth Firefox sidecar is up) plus a "Browser" card showing the real
  `browser.status` string and live `navigating` flag.

### Accepted on inspection (do not re-audit)
- `panels/apex.rs` Cairn target form fields, `panels/mobile.rs` MASVS check catalog,
  `scm.generate_ai_commit_message` are real, wired features — only their presentation
  was fixed in earlier passes.

## Residual sweep (2026-09-26, "complete everything") — CLEAN
Reviewed every remaining native panel and chrome file after pass four:
`panels/{scm,debug,debug_console,terminal,search,problems,output,ports,mcp_store,keybindings,outline,run_configs,jobs,canvases,logcat,vision,git_graph,diff_viewer}.rs`,
`ui/{status_bar,activity_bar,titlebar,context_menu,inference_health,input_box,quick_open,thought_process}.rs`,
`editor/view.rs` chrome.
Checks: every element with `cursor_pointer()` has a matching `on_mouse_down`/`on_click`
handler (counts are balanced per file); a regex pass found no handler whose body is
only `cx.notify()`; a string-literal pass found no hardcoded live-status labels
("Live", "Approved", "100%", "0 errors", fixed model names) outside the files fixed in
pass four. No remaining dead controls or fake data in the native stack known at this
point. `cargo check -p vscodium-rust`/`--tests` clean; **185 lib tests pass**.


Same policy: fabricate nothing; wire to real state or say plainly that it is not wired. `cargo check -p vscodium-rust`, `cargo check -p vscodium-rust --tests` clean; **185 lib tests pass**.

