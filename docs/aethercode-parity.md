# AetherCode → native parity

Port every AetherCode feature into this IDE in **pure Rust**: engine code in
`src-tauri/src/` (Tauri-free, so `--no-default-features` links it) and UI in
`src-native/` with gpui. The abandoned TypeScript shell is not a porting target
and nothing new should be added to `src/`.

Rules that keep this cheap:

- **Extend the panel that already exists** instead of adding a sibling. Most
  AetherCode panes have a native counterpart that is 80% there.
- Engine logic goes in `src-tauri/src/domain/**` with unit tests; `src-native`
  holds rendering, input, and polling only.
- Verify with `cargo check` in **both** `src-tauri` (`--no-default-features`)
  and `src-native` before calling anything done.

Status: ✅ done · 🔶 partial, gap named · ⬜ not started · ⏭ deliberately skipped

## Agent / chat

| # | Feature | Status | Native home |
|---|---------|--------|-------------|
| 1 | Conversation history: persisted across restarts, pin, archive, auto-title, workspace-scoped, Markdown export | ✅ | `state/chat_store.rs`, `panels/agent_studio.rs` |
| 2 | Model trajectory pane — step timeline, filter, failures-only, expandable detail | ✅ | `panels/trajectory.rs` + TRAJECTORY sidebar tab |
| 3 | Tool-call blocks (args / output / duration) | ✅ | `state/agent.rs`, `panels/agent_chat.rs` |
| 4 | Slash commands in the composer (11 commands, ↑/↓ + Enter) | ✅ | `panels/slash.rs`, composer palette in `panels/agent_chat.rs` |
| 5 | `@` mentions (files, docs, web) | ✅ | `state/mod.rs` |
| 6 | Permission prompts: tool approval wired end to end (was: dialog existed, nothing fed it, answer never reached the engine) | ✅ | `engine_events.rs` native `EventSink`, `state/mod.rs` |
| 7 | Conversation export to Markdown (prose + reasoning + tool calls) | ✅ | `state/chat_store.rs::to_markdown` |
| 8 | Background tasks + live elapsed time (was a frozen "Just now") | ✅ | `panels/jobs.rs` |
| 9 | Agent profiles (model + mode + sampling + approval + instructions), 4 built-ins, user-savable | ✅ | `state/agent_profiles.rs`, Studio → Agents |
| 10 | CUA — computer-use agent | ✅ **built, not ported** (upstream is a fail-closed stub): `domain::cua` — platform screen capture + `enigo` mouse/keyboard, `computer_use` tool classified Dangerous, off by default with `KORTEX_CUA=1` opt-in, re-checked gate, clamped coordinates, type/scroll/click caps, blocked-input detection, and a panel whose biggest control is DISARM. 18 tests. | `domain/cua/{mod,capture,input}.rs`, `domain/tools/cua_tools.rs`, `panels/computer_use.rs` |

## Editor / workspace

| # | Feature | Status | Native home |
|---|---------|--------|-------------|
| 11 | File tree, file search, directory browser | ✅ | `panels/explorer.rs`, `panels/search.rs` |
| 12 | Preview: images, docx/xlsx/pptx text, honest "open externally" for PDF/media, binary note; preview tabs refuse to save | ✅ | `domain/workspace/doc_preview.rs`, `render_file_preview` |
| 13 | Disk map (squarified treemap, drill-down, click-to-open) | ✅ | `domain/workspace/treemap.rs`, `panels/treemap.rs` |
| 14 | Whiteboard | 🔶 `panels/canvases.rs` — check parity | `panels/canvases.rs` |
| 15 | Git: change cards, branch switcher, graph, action menu | ✅ | `panels/scm.rs`, `panels/git_graph.rs` |
| 16 | Diff / patch viewer | ✅ | `panels/diff_viewer.rs` |
| 17 | Pending model edits: review, diff against disk, apply/reject/apply-all (engine queued them; nothing read the queue) | ✅ | `panels/proposals.rs`, PENDING EDITS bottom tab |

## Platform

| # | Feature | Status | Native home |
|---|---------|--------|-------------|
| 18 | Terminal, side-pane terminal | ✅ | `panels/terminal.rs` |
| 19 | Embedded browser + browser-use | ✅ | `panels/browser.rs` |
| 20 | Remote over SSH: probe, mirror, pull/push, remote exec, open mirror as workspace (logic moved out of the Tauri-only command layer) | ✅ | `domain/workspace/remote_ssh.rs`, `panels/remote.rs` |
| 21 | Settings portability: Export / Import buttons in the settings header, credentials excluded by construction, `.bak` on replace | ✅ | `domain/workspace/settings_bundle.rs`, `panels/settings.rs` |
| 22 | Update check + release notes via `/update` (never installs; feed overridable) | ✅ | `domain/services/update_check.rs`, `panels/slash.rs` |
| 23 | Welcome / onboarding | ✅ | `ui/welcome.rs` |
| 24 | Account + usage summary | ✅ ported as **local** stats, not quota: `domain::shell::usage_stats` tallies turns / output tokens / tool calls / wall time per model, persisted to `usage.json`, fed by the engine's existing `inference-progress` + `ai-tool-call` events. Shown as "Local usage" in `ui/inference_health.rs`. Input tokens omitted — the engine only reports them on the context-overflow path. | `domain/shell/usage_stats.rs`, `ui/inference_health.rs` |
| 25 | MCP servers, registry, resources | ✅ | `panels/mcp_store.rs` |
| 26 | Provider catalog: 23 templates + 86 model-capability rules, resolution faithful to upstream, memoized | ✅ | `domain/services/provider_catalog.rs`, picker chips |
| 27 | Hyperion `.hyp` holographic context layer | ⏭ Kortex is this shell's context engine | — |
| 28 | Mobile: Android emulator, iOS simulator, vphone-cli iOS VM **+ LAN attach** (pairing code, device label, frame pacing) | ✅ | `domain/mobile/vphone_cli.rs`, `panels/vphone.rs`, `docs/vphone-lan-demo.md` |
| 29 | Build Studio: prompt → app over the bridge, SSE phase stream, preview in-IDE, source download, project list | ✅ | `domain/services/build_bridge.rs`, `panels/build_studio.rs` |
| 30 | Engine log — every engine→UI event, bounded and summarised | ✅ | `panels/engine_log.rs` |
| 31 | Resource row: process RSS, CPU, host RAM, free disk on the workspace volume | ✅ | `ui/inference_health.rs`, `system_profile::volume_free_gb` |
| 32 | Feedback | ⏭ product chrome, no local value | — |

## What is left

1. **#14 Whiteboard** — the only feature still missing. Upstream has a freehand drawing canvas; this shell's
   `panels/canvases.rs` is agent dashboards, which is a different thing. Needs
   stroke capture + path painting in gpui.
2. A status-bar chip for "update available" would be nicer than `/update`
   alone — cosmetic, the capability is wired.
3. Reachability sweep — four registered panels had no activity-bar entry and
   were unreachable (`test_explorer`, `mcp_store`, `outline`, `keybindings`);
   now wired. Worth re-checking after any new panel.

## Fixes made along the way (not ports)

- `respond_tool_permission` never resolved the engine's oneshot sender, and the
  native shell installed no `EventSink` — so with auto-approve off every
  dangerous tool stalled 60s and auto-denied.
- Chat tool cards always rendered green "Done" regardless of `completed` or a
  denial; status, duration and failure detection now come from the call.
- `build.rs` in `src-native` used the Windows-only `winresource` crate
  unconditionally — no build on any other host.
- `gpu_offload.rs` called a bare `get()` under a macOS cfg.
- `ane.rs` gated its FFI on the architecture rather than on whether
  `libane_bridge.dylib` was actually linked, which broke **every** `cargo test`
  on Apple Silicon.

## Optimization notes

- Model capability resolution walks 86 regexes; memoized per model id
  (`provider_catalog::capabilities_for`).
- The trajectory timeline is rebuilt only when the transcript's fingerprint
  changes, not every 16ms frame (`trajectory::rows_cached`).
- Host resource sampling walks the process table, so it runs on the idle
  cadence and only while its panel is visible.
- A streaming vphone guest drives the 16ms render tick; everything else stays
  on the 250ms idle cadence.
- Remote guests are paced to ~15fps: unpaced, each full JPEG saturates WiFi and
  arrives in bursts.
- Conversation history writes are debounced (2s) instead of per token.
