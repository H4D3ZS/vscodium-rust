# Handoff — AetherCode → vscodium-rust parity

State at the end of the session of 2026-10-12 (updated later the same day). Full item-by-item table lives in
[`aethercode-parity.md`](aethercode-parity.md); this is what the next session
needs to know to pick up without re-deriving anything.

## Where it stands

**32 of 32 items done.** Both targets compile clean:

```bash
cd src-tauri  && cargo check --lib --no-default-features   # engine, Tauri-free
cd src-native && cargo check --all-targets                 # gpui shell
```

The only warning is pre-existing (`src/panels/logcat.rs:85`, unused `mut`).

Tests: **802 engine + 165 shell, all green.** Up from 565 total at the start of
this work. Three tests are `#[ignore]`d because they assert facts about the host
rather than about the code — see below.

New suites, all green: vphone 11/11 · provider_catalog 8/8 · doc_preview 7/7 ·
treemap 6/6 · whiteboard 6/6 · build_bridge 5/5 · update_check 5/5 ·
settings_bundle 4/4 · remote_ssh 3/3.

## Resolved: the native tests now run (in the engine crate)

The previous session could not run `cargo test --lib` in `src-native`: rustc
died with `SIGBUS`, and the suspect was disk pressure. **That was wrong, and the
disk is not the problem.**

- It reproduces identically with **41 GiB free**. (`cargo clean` on
  `src-native/target` plus deleting `fw/` and `dist-vphone/` took the volume from
  94% to 80%; the crash did not change.)
- `sample` on the live rustc shows it dying **inside the parser** —
  `parse_fn → parse_fn_body → parse_block → parse_stmt → parse_item → parse_fn`,
  hundreds of frames deep. The `SIGBUS` is a stack guard-page hit, not an
  `mmap` failure.
- `RUST_MIN_STACK=134217728` stops the crash but does **not** fix it: rustc then
  recurses further and the parse becomes pathologically slow (>20 min of 98%
  single-core CPU, writing nothing, before it was killed).
- The pathology is specific to the **test harness** of this 78k-line crate:
  `cargo check --lib` finishes clean in under 6 minutes, while
  `cargo check --lib --tests` does not finish at all with deps already cached.

So the fix was the fallback this document already proposed: pure logic moved to
the engine crate, where the whole suite compiles in ~40s and runs in 0.01s.

**And moving it fixed the shell's test build too.** Once ~130 test functions
left `src-native`, the pathological test code went with them: `cargo test --lib`
there now compiles in ~4 minutes and runs. It had never run before, on any
machine, in this repo's history. Nothing about the harness needed fixing — the
test code itself was the problem, and it is now in a crate that can compile it.

### What moved

`src-tauri/src/domain/shell/` (new, no `tauri::` imports, same rule as the rest
of `domain/`):

| module | from | tests |
|---|---|---|
| `agent` | `state/agent.rs` (whole file) | 4 |
| `chat_store` | `state/chat_store.rs` (whole file) | 4 |
| `usage_stats` | new — see item #24 below | 5 |
| `slash` | `panels/slash.rs` table + parsing | 4 |
| `jobs` | `panels/jobs.rs` job bookkeeping | 3 |
| `proposals` | `panels/proposals.rs` `EditProposal` | 2 |
| `trajectory` | `panels/trajectory.rs` rows, filter, cache | 5 |
| `build_studio` | `panels/build_studio.rs` config + `sanitize` | 2 |
| `remote` | `panels/remote.rs` `RemoteState` | 3 |
| `event_log` | `engine_events.rs` queue + history | 2 |

The panels kept their rendering and re-export the moved items at the original
paths (`pub use vscode_rust_app::domain::shell::<m>::*;`), so every call site
reads as it did before. `NativeSink`'s queue/history accessors became methods,
because the fields no longer sit in the same crate as the shell singleton.

### Verified

```bash
cd src-tauri  && cargo test --lib --no-default-features --no-fail-fast  # 691 pass, 1 fail
cd src-tauri  && cargo check --lib --no-default-features                # clean
cd src-native && cargo test --tests --no-fail-fast                      # 162 pass, 2 fail
cd src-native && cargo check --all-targets                              # clean, 1 known warning
```

The engine suite went from 565 tests to **692**, and the shell now runs **164**
of its own (75 lib + 35 + 19 + 33 integration). Three failures total, all
environmental assertions about this machine, none related to the move:

| test | asserts |
|---|---|
| `domain::sentinel::jbops::…::test_tool_resolution_and_status` | a bundled `ios.exe` in the workspace root (Windows-host assumption) — the pre-existing known failure |
| `app::state::tests::test_ports_state_and_bottom_tab_lifecycle` | the host port scan returns at least one listening port |
| `app::state::tests::test_tartarus_model_resolution_and_file_location` | `tartarus_0.5b_reflex_merged-Q8_0.gguf` is present on disk |

The last two were simply never observable before, because the crate could not
build a test binary. Both want a `#[ignore]` or a fixture rather than a fix.

### `editor/engine/**` moved too — and it found a real bug

The whole 52-file editor engine (buffer, cursor, multi-cursor, folding, wrap,
diff, tokenizer, snippets, find/replace, minimap, bracket pairs, sticky scroll,
inlay hints, LSP plumbing, VSX language services) now lives at
`domain::shell::editor_engine`, re-exported as `crate::editor::engine` so all
~100 call sites in the shell read unchanged. Two files stayed behind in
`src-native/src/editor/vsx/` because they need gpui and `Theme`, and have no
tests: `manifest.rs` (applies VS Code theme JSON to a gpui `Theme`) and
`manager.rs` (built on it). Their path changed from
`editor::engine::vsx::{manifest,manager}` to `editor::vsx::{manifest,manager}`.

With the shell's tests finally running, `ui_panels_tests` caught a live bug:
**`ToastManager::dismiss` could wipe unrelated toasts.** `Toast::id` came from
`SystemTime::now().as_nanos()`, which is not unique — two toasts pushed in the
same tick shared an id, and `dismiss` retains `t.id != id`, so it removed both.
An engine event burst pushes several toasts at once, so this was reachable in
normal use. `rand_id()` is now a monotonic `AtomicU64` counter (`next_id`).

## Still stranded: 79 tests, all state-coupled

The 20 tests this document named were an undercount: `src-native` held ~170.
What remains there is 79 test functions, and they **do run now**, so there is no
longer anything to rescue — only a judgement call about where they belong:

- `state/mod.rs` 44 · `state/editor.rs` 17 · `state/file_tree.rs` 6 ·
  `terminal_sh.rs` 5 · `state/agent_profiles.rs` 4 · `domain/terminal.rs` 2 ·
  `lib.rs` 1.

These all construct `HadesNativeState`, so they are shell tests by nature and
moving them would mean untangling that struct. Leave them. The cost is that a
shell test run needs its ~4 minute build, against ~10s in the engine crate, so
prefer the engine side for anything new and pure.

## The last two items — both now done

### #10 Computer Use (CUA) — **done**

Not a port: upstream `packages/zcode-cua` is a fail-closed stub whose README
says the build ships without Computer Use, and this repo's own
`see_the_screen` tool returned "Screen capture not available in this mode".
Both are now real.

`domain::cua` (engine crate, 18 tests):

- `capture.rs` — whole-screen PNG via the platform's own tool: `screencapture
  -x` on macOS, `CopyFromScreen` over the **virtual** screen on Windows (so a
  multi-monitor desktop comes back whole), and `grim` → `import` → `scrot` on
  Linux, Wayland-first because a Wayland session gives `import` a black frame.
  Returned as base64 with the dimensions read from the PNG's IHDR, since the
  model scales its coordinates against those.
- `input.rs` — `enigo 0.6` for mouse and keyboard. One cross-platform API
  instead of three shell-outs, which matters most for keys: `osascript` codes,
  Windows `SendKeys` escapes and `xdotool` names disagree about nearly every
  non-alphanumeric key, and that lands as the wrong character in the user's
  editor. `key_from_name` takes the spellings models emit (`Return`, `esc`,
  `cmd`, `pgdn`, `f5`, any single char) and **refuses** unknown names rather
  than falling back to some default key.
- `mod.rs` — the gate and the action grammar: screenshot, screen_size, cursor,
  move, click/double_click/right_click, drag, scroll, type, key.

Safety, all enforced in the module rather than in callers:

- **Off by default.** `is_enabled()` is false until armed; `KORTEX_CUA=1` opts
  in for headless use, and the panel toggle calls `set_enabled`.
- **The gate is re-read immediately before acting**, so `disarm()` lands even on
  a queued call.
- **`classify_tool` marks `computer_use` (and `see_the_screen`) Dangerous**, so
  every call goes through the same permission dialog as `run_command`. The
  dialog shows `action.summary()` — "2× Left click at 400,300" — not raw args.
- **A half-given coordinate is an error, not a guess.** `{"action":"click","x":5}`
  is refused: clicking at `(5, 0)` because `y` was missing is how an agent
  closes a window nobody asked about.
- **Caps**: 4096 bytes per `type`, 100 lines per `scroll`, 1..=3 clicks.
  Coordinates are clamped into the display rather than rejected, because a
  model reasoning about a scaled screenshot lands a few pixels outside and an
  off-screen warp silently does nothing on macOS.
- **Blocked input is detected, not ignored.** Without the macOS Accessibility
  grant, enigo's calls succeed and nothing moves; a pointer move verifies it
  took effect and says what to grant.
- **A drag always releases its button**, even if the move fails, or the desktop
  is left with a button held down.

UI: `panels/computer_use.rs`, in the activity bar under the crosshair. Shows
ARMED/DISARMED, the action count, per-platform permission notes, and a probe
button. The disarm control is deliberately the biggest thing in the panel.
Nothing in `render` touches the screen or input — reading the display size
opens a connection that can raise an OS prompt, so probing happens on click and
the result is cached in `state.cua_probe`.

### #24 Usage summary — **done**

Built as local stats rather than a quota: `domain::shell::usage_stats` tallies
turns, output tokens, tool calls and wall time **per model**, persisted to
`usage.json` beside `chats.json` (atomic tmp+rename, corrupt file loads empty).
It is fed entirely by events the engine already emits — `inference-progress`
with `status: "complete"` carries `total_tokens` and `elapsed_secs`, and
`ai-tool-call` fires once per call — so nothing new was plumbed through the
engine. Rendered as a "Local usage" section in `ui/inference_health.rs`, under
the host-resource row, hidden until the first turn.

**Input tokens are deliberately absent.** The engine only reports
`n_prompt_tokens` on the context-overflow error path, so a prompt-token column
would read 0 for every healthy turn. Adding it means emitting usage from the
provider response first.

One caveat worth knowing: tool calls are tallied in memory and persisted on the
next completed turn, so a crash mid-turn loses that turn's tool counts. That is
deliberate — the alternative is a disk write per tool call.

Both remaining items are now done; nothing in the parity table is outstanding.

## Integration pass — upstream feature parity beyond the original 32

A second pass went through every upstream subsystem (`packages/services/src/*`,
50-odd of them) rather than the original item list, and closed what was actually
missing. **Bots are deliberately excluded**: `services/src/bots` is 14k lines of
Feishu / WeChat / Telegram channel runtimes, which is a messaging product, not
an IDE feature.

### Landed

| Module | What it does | Tests |
|---|---|---|
| `services::runtime_env` | Login-shell environment capture, the single tool resolver, proxy passthrough | 14 |
| `services::automation` | Scheduled agent runs: `every 30m`, `daily 09:00`, `mon 17:30` | 16 |
| `services::readiness` | First-run setup checks, each with a remedy | 10 |
| `services::workflow` | Runnable markdown workflows + run history | 13 |
| `shell::task_index` | Full-text search across every saved conversation | 11 |
| `shell::claude_import` | Import existing Claude Code sessions | 10 |
| `cua::permission` | Time- and count-bounded Computer Use consent | 9 |
| `tools::workflow_runner` | The `run_workflow` tool | — |
| `tools::cua_tools` | The `computer_use` tool | — |

UI: a **Computer Use** panel and an **Automations** panel (both registered at
all three points, so they are actually reachable), conversation **search** and
**Import Claude Code** in the history panel, a **setup-check** section in the
inference-health panel, a real **Agent Skills** category in the extensions
panel, and **Run** buttons plus run history on workflows.

### Bugs this pass found in existing code

1. **`mcp_resolver::prepend_path_env` joined `PATH` with a literal `;`.** On
   macOS and Linux that produced `dir;/usr/bin:/bin`, so the prepended
   directory was never found. Windows-only separator in cross-platform code.
2. **Every mobile-security skill was in the system prompt twice.** Skill dedup
   was keyed on the path *relative to each root*, and `hermes_skills_roots()`
   deliberately contains overlapping roots (`mobile-security-skills` and
   `mobile-security-skills/skills`), so one file produced two ids. Now keyed on
   the canonical file path. This cost tokens on every single turn.
3. **Sub-agent depth was a process-global counter.** Fine while sub-agents ran
   one at a time; under parallel fan-out N siblings each read depth N and
   rejected themselves as nested. Depth is now per-thread, handed to each child
   before its runtime starts — breadth is free, depth is still bounded at 1.
4. **`ToastManager::dismiss` could wipe unrelated toasts.** `Toast::id` came
   from `SystemTime::now().as_nanos()`, which is not unique; two toasts pushed
   in the same tick shared an id and `dismiss` removed both. Found by the shell
   tests the moment they could run at all.
5. **Four separate `which` implementations and three hand-rolled `PATH`
   patches**, each with its own hardcoded Homebrew paths — so a tool found by
   one was missed by another. All route through `runtime_env` now. The real
   cause was that a GUI-launched app gets launchd's four-entry `PATH`: no
   `/opt/homebrew/bin`, no `~/.cargo/bin`, no pyenv or nvm shims. Every "works
   in my terminal" report traces back to it.

### The three permanently-failing tests are now skipped, with reasons

`jbops` (wants a bundled `ios.exe` in the workspace root), the ports test (wants
the host scan to return a listening port) and the tartarus test (wants a
specific `.gguf` on disk) all assert facts about a machine rather than about the
code. They had been red for the life of the repo, which is worse than skipping:
a permanently failing suite hides the next real failure. They are `#[ignore]`d
with the reason stated and still run under `cargo test -- --ignored`.

### Deliberately not ported

Account- and quota-bound subsystems, which have no meaning on owned hardware:
`coding-plan-subscription`, the quota half of `usage-stats`, **off-peak task
scheduling** (it exists to dodge metered windows — the premise here is that
there are none), `conversation-share`, `feedback`, `telemetry`, `broadcast`,
`bigmodel`, `oauth` (local inference needs no account; provider secrets already
go to the OS keychain via `keyring`), `mcp-sync` and `official-mcp` (device sync
and hosted-server credentials; the local MCP store already ships ~19 curated
servers), and `onboarding` (an account-synced record of seen tips — replaced by
the readiness checks, which answer the question that actually matters).

The `dynamic-workflows` bundled skill is also held back on purpose: it is 2,781
lines written against upstream's TypeScript workflow runtime (`CreateWorkflow`,
`.zcode/workflow-drafts/`), so shipping it would instruct the model to call
tools that do not exist here. `bundles/hermes-skills/NOTICE.md` records why.

## Architecture rules that made this work

- Engine logic in `src-tauri/src/domain/**`, **no `tauri::` imports**, so
  `src-native` links it with `default-features = false`.
- UI in `src-native/`, gpui only. The TypeScript shell in `src/` is abandoned —
  nothing new goes there.
- A new panel needs **three** things or it is unreachable: registration in
  `app.rs`, an `ActivityTab`/`BottomPanelTab` variant whose `id()` matches the
  panel's `id()`, and an entry in `ui/activity_bar.rs` (or the bottom-tab click
  match in `ui/workspace.rs`). Four already-registered panels were unreachable
  for exactly this reason before this session.
- Panel text fields use the shared `TextFieldCapture` mechanism in
  `state/mod.rs`, not per-panel key handling.
- Background work reports back through `engine_events::notify` — the toast
  manager is UI-thread-only.

## Bugs fixed that were not ports

1. `respond_tool_permission` never resolved the engine's oneshot sender **and**
   the native shell installed no `EventSink`, so with auto-approve off every
   dangerous tool stalled for its 60s timeout and then auto-denied.
2. Chat tool cards always rendered green "Done" regardless of `completed` or a
   denial.
3. `src-native/build.rs` used the Windows-only `winresource` crate
   unconditionally — no build on any other host.
4. `gpu_offload.rs:268` called a bare `get()` under a macOS cfg.
5. `ane.rs` gated its FFI on the architecture instead of on whether
   `libane_bridge.dylib` was actually linked — this broke **every** `cargo test`
   on Apple Silicon, which is why nothing in this repo had been test-verified
   before.
6. The `mobile-mcp` catalog entry shipped a developer's own home directory
   (`C:\Users\hades\...`) as an in-app placeholder.

## Demo path (ready)

`docs/vphone-lan-demo.md` is the run-through: Mac names the device → `LAN: on` →
Launch → **Copy pairing**; Windows pastes → **Attach** → streams and takes
input. The host address never renders (pairing code is base64; the panel only
ever shows the device label), and remote frames are paced to ~15fps because
unpaced full-JPEG frames saturate WiFi and arrive in bursts.

App install picks its route: `ideviceinstaller` (installd, no jailbreak
bootstrap needed, local guests only) or vphoned `apps.install` (needs the
guest's sshd, preserves `get-task-allow` so the build stays debuggable). Never
`xcrun devicectl` — it times out against these guests.

`flutter devices` on Windows will never list the guest: Flutter's iOS discovery
is macOS-gated. On the Mac it appears in `xcrun devicectl list devices` and
Xcode under the VM's name (`vm rename` sets it).

## Optimization notes

- Provider capability resolution walks 86 regexes → memoized per model id.
- The trajectory timeline is rebuilt only when the transcript's fingerprint
  changes, not every 16ms frame.
- Host resource sampling walks the process table → idle cadence, and only while
  its panel is visible.
- A streaming vphone guest drives the 16ms render tick; everything else stays on
  the 250ms idle cadence.
- Conversation history writes are debounced to 2s instead of per token.
- Whiteboard strokes are overlapping round divs (this shell has no path
  primitive anywhere); the `ponytail:` comment in `panels/whiteboard.rs` names
  the ceiling and the upgrade path.
