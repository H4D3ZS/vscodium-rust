# Cyber-Ifrit IDE — Completion Plan & Milestones

**Owner:** Rolando H. Ferrer Jr. (H4D3ZS / Cyber Ifrit)
**Purpose:** Self-contained handoff for a CLI coding agent (e.g. a Sonnet
session) with **no prior conversation context**. This doc is the single source
of truth for finishing the IDE: what is already built and verified, what
remains, the exact order to do it in, and how to verify each step. Read §0–§3
fully before touching code.
**Status date:** 2026-10-04
**Branch:** `feat/isentinel-mobhunt` (no upstream — safe to commit locally)

---

## 0. Goal, stated precisely

Ship a production-usable, open-source IDE ("Cyber-Ifrit") with four pillars:

1. **Complex software engineering** — the IDE core (editor, LSP, git, terminal,
   test runner, agent harness) is solid and end-to-end functional.
2. **AI-assisted model stack** — local inference via **Lemonade** (AMD) using
   **MiMo-V2.6-Distill-Qwen-9B** and **Qwen3.8-27B (dense)**: downloadable,
   selectable, and actually driving chat/apply/autocomplete.
3. **Mobile development tools** — iOS *and* Android: build → sign → deploy →
   run → live mirror, on real devices.
4. **Security / mobile-security / auditing** — the Cyber Ops suite (DAST,
   proxy, repeater, intruder, OAST, JS-bundle intel, mobile static audit,
   cross-app fingerprint matching, live correlation, Frida bypass scripts),
   usable on authorized targets.

**What "done" means for each pillar:** a real user can do the pillar's core
task through the GUI, against real inputs (a real repo, a real local model, a
real device, an authorized target), with no console errors and no dead buttons.
Compile-green is necessary but **not** sufficient — see §3.

---

## 1. Ground rules for the executing agent (READ FIRST)

These are hard-won from the session that produced the current state. Violating
them re-introduces bugs that were already fixed.

1. **Verification gate after every commit** (ARCHITECTURE.md §6):
   ```bash
   cd src-tauri && cargo check && cargo test --lib
   cd ..        && npm run typecheck && npm test   # npm test runs check-architecture.mjs + vitest
   ```
   One concern per commit. Never commit red.

2. **Frontend layering is enforced by `scripts/check-architecture.mjs`.**
   Components in `src/components/` and `src/store/` **must not** call `invoke()`
   directly. New feature path: domain interface `src/domain/<ctx>/I*.ts` →
   Tauri adapter `src/infrastructure/<ctx>/Tauri*.ts` → component imports the
   adapter singleton. There is a grandfathered baseline (98 files) in
   `scripts/architecture-baseline.json`; **never grow it**. New files must be
   clean. (Reference: the MobHunt/Fingerprint/Correlation panels added this
   session all follow this — copy their shape.)

3. **Rust Tauri commands are thin wrappers** over testable `domain/` functions
   (ARCHITECTURE.md §1–2). Register every command in the single
   `invoke_handler!` in `src-tauri/src/lib.rs`.

4. **`idevice` crate + `#[tauri::command]` = a known rustc HRTB trap.** The
   crate's `IdeviceService::connect` / `RsdService::connect_rsd` are async-fn-in-
   trait defaults taking `&dyn Trait`; rustc cannot prove their future `Send`
   "for every lifetime" when nested inside a `tauri::command` ("implementation
   of `Send` is not general enough"). **Do not fight it call-by-call and do not
   `Box::pin` it** — neither works. The fix (already applied in
   `coredevice/mirror.rs`): run the whole idevice session on a **dedicated OS
   thread with its own `current_thread` tokio runtime** (`block_on`), which has
   no `Send` bound. Any *new* idevice-touching command must follow that pattern.

5. **The orphaned-module diagnostic** (how four real gaps were found this
   session): rank `domain/` submodules by size, then check whether each is
   actually reachable from a `#[tauri::command]` **and** a UI component. A module
   that compiles and has tests but no command/UI is dead. **Caveat that caused a
   false positive:** `grep` for the module *path* misses bare-function imports
   (`use foo::bar; ... bar()`). Always confirm by searching the actual
   **function names** and checking real call sites before declaring something
   orphaned — and before declaring it *working*.

6. **Do not delete code without explicit user approval.** There is harmless dead
   duplicate code (e.g. `domain/workspace/test_runner_service.rs` is superseded
   by `application/commands/test.rs`; the real Test Explorer uses the latter).
   Leave it; flag it; let the user decide.

7. **`.reference/` is gitignored** — it holds cloned protocol source
   (`idevice`, `pymobiledevice3`) used to build the iOS mirror. Keep it for
   reference; never commit it.

8. **Submodules** `kortex` and `mobile-security-skills` show as modified in
   `git status`. Those pointer changes were **not** made deliberately this
   session — **do not stage them** unless the user asks.

9. **UI budget** (ARCHITECTURE.md §4): codicons only (no emoji/inline SVG),
   theme tokens only (no raw hex), CSS transitions ≤150ms on
   opacity/color/transform only.

---

## 2. Current state (built & verified this session, 2026-10-04)

All of the following is **in the working tree, staged, not yet committed.**
Verified green: `cargo build` (links `vscode-rust-app.exe`), `cargo test --lib`
(677 pass), `tsc --noEmit` clean, `vitest` (132 pass), `check-architecture.mjs`
(0 new violations), `vite build` clean, and `npx tauri dev` boots live with zero
startup errors.

| Area | Component | File(s) | State |
|---|---|---|---|
| **iOS mirror** | Pure-Rust CoreDevice screen mirror | `src-tauri/src/domain/mobile/coredevice/{mod,hevc,mirror}.rs` | Built. usbmux→RSD tunnel→DisplayService XPC→RTP/HEVC via `idevice` crate (git rev `d32c8189`, `display_stream` feature). `hevc.rs` SPS/emulation-prevention parse — **5 unit tests pass**. Transport is `idevice`'s, not hand-rolled. **NOT hardware-verified.** |
| iOS mirror | HID input (tap/swipe) | `coredevice/mirror.rs` | `UniversalHidServiceClient` on same tunnel; commands `coredevice_hid_tap`/`coredevice_hid_swipe`. Only works while a media stream is active (device gates synthetic HID on it). |
| iOS mirror | Click-on-video | `coredevice/mirror.rs::run_mouse_bridge` | mpv `--input-ipc-server` + `mouse-pos` property + `input.conf` MBTN bindings → scaled to device px → HID. Verified against mpv's documented JSON IPC, **not** against a live window. |
| iOS mirror | UI | `src/components/IPhoneMirrorPanel.tsx` | "▶ HEVC Mirror (mpv)" button + numeric HID fallback controls. Mounted via `UnifiedEmulatorPanel` (right sidebar) — unchanged mount point. |
| **Web security** | Repeater `follow_redirects` bug | `src-tauri/src/domain/security/repeater.rs` | **Fixed** — `ManualRequest` was missing `#[serde(rename_all="camelCase")]`, so the "Follow redirects" checkbox was silently inert. |
| **Mobile security** | MobHunt iOS/Android static audit | `application/commands/mobhunt.rs` (5 cmds), `components/security/MobHuntPanel.tsx`, `domain/security/IMobHuntRepository.ts`, `infrastructure/security/TauriMobHuntRepository.ts` | **Wired end-to-end.** The 4800-line engine (`domain/mobhunt/`) was fully orphaned (0 commands, 0 UI). Now scans `.ipa`/`.apk`/extracted dir → secrets, endpoints, CVSS findings, H1 report + PoC. Tab in Cyber Ops hub. |
| **Mobile security** | Cross-app fingerprint network | `application/commands/fingerprint.rs` (8 cmds), `components/security/FingerprintPanel.tsx` + interface/adapter | **Wired.** SQLite store at `~/.cyber-ifrit/fingerprint.sqlite3`. Scope-gated match. Was orphaned. |
| **Mobile security** | Live correlation engine | `application/commands/correlation.rs` (7 cmds), `components/security/CorrelationPanel.tsx` + interface/adapter | **Wired + auto-fed.** Intercept Proxy flows → `NetworkEvent`; Bundle-Intel findings → `StaticFinding`. Surfaces "secret confirmed live in traffic". Was orphaned. |
| **Mobile security** | Frida bypass scripts | `domain/sentinel/mobile.rs` (`FlutterBoringSsl` variant), `components/security/SecurityArsenalPanel.tsx` | **Wired + UI.** `sentinel_gen_frida_script` had no UI; `frida_presets.rs` (Flutter/OkHttp/SecTrust/root) was wired to nothing. Reconciled: added Flutter variant reusing preset content, added Arsenal tool card (Android/iOS/Flutter SSL-unpin + root-hide). |
| **AI models** | Lemonade catalog lookup | `src/model_capabilities.ts` | **Fixed + extended.** `providerModelDbs.lemonade` was `{}`, so `localModels` (exact caps) was dead; a `"qwen"` substring fuzzy-match masked it. Now `lemonade: localModels`. Added `MiMo-V2.6-Distill-Qwen-9B-GGUF` entry (262k ctx). |
| **Security UX** | Unified pentest workspace | `src/components/BrowserSurface.tsx` | 11-tool tab strip (Browser + Vega/Proxy/Repeater/Intruder/OAST/MobHunt/Fingerprints/Correlation/Bundles/Arsenal) in the External Browser panel (Ctrl+Shift+U). Reuses the exact sidebar panel components — not a reimplementation. Sidebar Cyber Ops tab (shield icon) **left intact** (user to decide if it's retired). |
| **Env** | Claude Code telemetry hardening | `~/.claude/settings.json` (NOT in repo) | `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC`/`DISABLE_TELEMETRY`/`DISABLE_ERROR_REPORTING` = 1. |

**Known open issues surfaced by the live boot (not regressions):**
- `[lemonade] Qwen3.8-27B-GGUF-IQ3_XXS did not load — check lemonade list` →
  runtime/model-config, M1.
- Tauri version skew: `@tauri-apps/api 2.10.1` vs `tauri 2.11.5`,
  `@tauri-apps/plugin-dialog 2.6.0` vs `tauri-plugin-dialog 2.7.3` → M5.
- `vite build` warns: 4.4 MB `monaco` chunk; several
  `[INEFFECTIVE_DYNAMIC_IMPORT]` (a module both statically and dynamically
  imported) → M5.
- `[PressResponder] rendered without a pressable child` console warn → M5.

---

## 3. Verification policy (why "it compiles" is not "it's done")

For each milestone, the acceptance criterion is a **behavioral** check, not a
build check. The ladder, strongest last:

1. `cargo check` / `tsc` — types line up. (necessary, weak)
2. `cargo test` / `vitest` — unit logic holds.
3. `cargo build` + `vite build` — it links and bundles into a real artifact.
4. `npx tauri dev` boots with no startup errors.
5. **GUI interaction** — a human (or the automation harness from M7) clicks the
   actual button and sees the real result. **This is the bar for "done".**
6. **Real-input** — against a real model / real device / authorized target.

Steps 5–6 are what remain for most pillars. Flag every task below with its
highest *currently-passing* rung and what's needed to reach rung 5–6.

---

## 4. Milestones

Ordered by dependency and value. Each: **objective**, **tasks** (concrete, with
paths), **acceptance**, **gating** (what human/hardware input is required).

### M0 — Consolidate the current green work  *(blocker for everything; ~15 min)*
**Objective:** get the verified session work into commits so it's not lost and
history is reviewable.
**Tasks:**
- Confirm green: run the full §1 verification gate.
- Commit the staged tree on `feat/isentinel-mobhunt`. Suggested split (use
  `git add -p` on `lib.rs`/`commands/mod.rs` which are shared), or one
  comprehensive commit if splitting risks a red intermediate:
  1. `feat(mobile): pure-Rust CoreDevice iOS mirror (video+HID+click-to-tap)`
  2. `feat(security): wire MobHunt / fingerprint / correlation engines + UI`
  3. `feat(security): Frida bypass UI + Flutter BoringSSL preset`
  4. `fix(security): Repeater follow-redirects serde casing`
  5. `fix(ai): surface local model catalog via Lemonade provider`
  6. `feat(security): unified pentest workspace in browser panel`
- Do **not** stage `kortex` / `mobile-security-skills` submodule pointers.
**Acceptance:** `git status` clean except submodules; gate green on the final
commit.
**Gating:** none. (If the user wants it pushed/PR'd, that's an explicit ask.)

### M1 — AI model stack actually usable (MiMo-9B + Qwen-27B)  *(highest product value)*
**Objective:** a user picks MiMo-9B or Qwen-27B in Settings → AI Models, it
downloads via Lemonade, and it drives chat/apply.
**Tasks:**
- Trace the pull path: `src/components/settings/LemonadeSettingsPanel.tsx` →
  `pull_lemonade_model` (`application/commands/ai.rs`) →
  `providers.rs::pull_lemonade_model` (POSTs `{model_name}` to `/api/v1/pull`
  then `/v1/pull`). Confirm the **exact model name Lemonade expects** for each
  target (likely the HF repo id, e.g. `ggml-org/MiMo-V2.6-Distill-Qwen-9B-GGUF`
  or a Lemonade-registry alias — verify with `lemonade list` and Lemonade's pull
  API docs). The catalog key in `model_capabilities.ts::localModels` must match
  what `list_models('lemonade')` returns, or the selector won't map caps.
- Fix the boot error `Qwen3.8-27B-GGUF-IQ3_XXS did not load`: find where that
  model id is auto-loaded (grep `Qwen3.8-27B` in `src-tauri/src` and `src`),
  confirm the quant/name exists on the configured Lemonade server, make the
  default-load tolerant (don't hard-fail boot if the model isn't present; log +
  offer to pull).
- Ensure both models appear in the model selector (`src/components/settings/`
  AI Models section + `src/model_capabilities.ts`) with correct context windows
  (MiMo 262144, Qwen3.8-27B 262144) and reasoning/FIM flags.
- Wire `recommendedLocalModels` (currently exported but unused in
  `model_capabilities.ts`) into the Lemonade panel's "suggested models" UI, or
  delete it — don't leave dead exports.
**Acceptance (rung 6):** with Lemonade running, select MiMo-9B → it pulls →
agent chat returns a completion from it; same for Qwen-27B.
**Gating:** needs a running Lemonade server + disk for the GGUFs (user machine).

### M2 — iOS mobile dev, hardware-verified
**Objective:** the CoreDevice mirror and deploy/run flow work on the real
jailbroken iPhone XR.
**Tasks:**
- Hardware-verify the mirror: pair XR over USB, open mobile panel, "▶ HEVC
  Mirror (mpv)". Needs `mpv` on PATH. Watch `coredevice:mirror-log` events.
  Expected failure modes to handle: camera/mic-in-use (CoreDevice error 9022 —
  see `pymobiledevice3` display_service notes in `.reference/`), DDI not mounted,
  device locked. Add clear UI surfacing for each.
- Verify click-on-video scaling is correct (tap lands where clicked) and
  tune the tap-vs-swipe threshold (`run_mouse_bridge`, currently 6px).
- Verify the existing deploy/run chain (`iphone_deploy`, `ios_run`,
  `iphone_tunnel_start`, WDA control) still works alongside the new mirror.
**Acceptance (rung 6):** live screen in mpv, clicking taps the device, an app
builds+installs+launches on the XR.
**Gating:** **physical XR + USB + mpv.** Human-run; agent prepares exact steps
and interprets logs.

### M3 — Android mobile dev, end-to-end
**Objective:** build → install → run → logcat → mirror on a real Android
device/emulator; MobHunt scans a real APK.
**Tasks:**
- Verify the Android path is reachable and working: `GradleToolsPanel`,
  `LogcatPanel`, `AndroidEmulatorDisplay`, `adb_*` commands (`domain/mobile/
  android_sdk.rs`, `application/commands/android.rs`). Confirm adb/scrcpy
  resolution (`domain/mobile/scrcpy.rs`).
- Run MobHunt against a real `.apk` (`mobhunt_scan_apk`) and confirm the report
  (permissions, exported components, network-security-config, secrets) renders.
- Confirm the Frida Android SSL-unpin script generates and the inject
  instructions are correct for a rooted device.
**Acceptance (rung 6):** an APK installs+runs on device/emulator, logcat
streams, MobHunt produces findings on a real APK.
**Gating:** Android SDK + a device/emulator (user machine).

### M4 — Security / auditing suite, verified on authorized targets
**Objective:** every Cyber Ops tool produces real results on an authorized
target, end-to-end.
**Tasks (each is rung-6 verify + fix-what-breaks):**
- **Vega DAST** (`vega_scan`): run against an authorized test app (e.g. DVWA /
  juice-shop on localhost), confirm SQLi/XSS/CMDi/SSRF alerts + SARIF/MD export.
  Confirm `assert_authorized` gate.
- **Intercept Proxy**: route a browser through `127.0.0.1:8888`, confirm flows
  capture + replay; confirm each flow auto-feeds Correlation.
- **Repeater**: confirm the now-fixed "Follow redirects" actually follows.
- **Intruder**: confirm `§` payload fuzzing + anomaly flagging.
- **OAST**: confirm callback capture; set a reachable public host for non-local
  targets (`oast_start` publicHost).
- **Bundle Intel** (chunk-secrets): confirm JS-chunk secret scan + the
  Correlation auto-feed.
- **MobHunt / Fingerprint / Correlation**: seed the fingerprint DB
  (`fingerprint_add_component`/`_add_vuln`) and confirm a scored match; confirm
  a secret found by Bundle-Intel + seen in a Proxy request surfaces in
  Correlation.
- Apply the server-side `authorized` gate uniformly (Vega has it; audit the
  other active scanners for parity — a flagged item from earlier in the session).
**Acceptance:** each tool returns real findings on an authorized target with no
console/IPC errors.
**Gating:** authorized test targets (DVWA/juice-shop locally is fine).

### M5 — Core-engineering hardening & polish
**Objective:** remove the rough edges that make it feel unfinished.
**Tasks:**
- Resolve the Tauri version skew: bump `@tauri-apps/api` → 2.11.x and
  `@tauri-apps/plugin-dialog` → 2.7.x in `package.json` to match the Rust
  crates; re-run the gate. (Low risk, high "production-ready" signal.)
- Bundle/perf: address the `[INEFFECTIVE_DYNAMIC_IMPORT]` warnings from
  `vite build` (a module imported both statically and dynamically defeats the
  split — pick one per module: `ToastManager`, `memoryGovernor`, `aim-vfs`,
  `mlStudio`, `hermes/bridge`, `PlanProceedCard`, `WalkthroughCard`,
  `resolveEmulatorProject`). Consider manualChunks for the 4.4 MB monaco chunk.
- Fix the `[PressResponder] without a pressable child` warning (a HeroUI/React
  Aria misuse somewhere in the tree — grep usages).
- Reconcile dead duplicate `domain/workspace/test_runner_service.rs` vs the live
  `application/commands/test.rs` path — **ask the user** before deleting; the
  real Test Explorer uses `test.rs`.
- Run the orphaned-module diagnostic (§1.5) across remaining large domains not
  yet swept (`ai` 20k lines, `tools` 9k, `services`, `memory`) to catch any
  other built-but-unwired capability.
**Acceptance:** `vite build` warning count drops; no version-skew warning on
boot; gate green.
**Gating:** none.

### M6 — Release & packaging
**Objective:** a distributable build users can install.
**Tasks:**
- Follow `docs/release.md`. `npm run build:tauri` (prebuild sidecar → vite build
  → `tauri build`). Confirm bundles for the target OS(es).
- Verify the updater config (`tauri-plugin-updater`, `updater_pubkey.pem`) and
  bundle signing.
- Smoke the packaged artifact (not just dev): launch the installed build, open a
  folder, run agent chat against Lemonade, open Cyber Ops.
- Tag a release per the AMD/Lemonade timeline (Jeremy Fowers wants a dated
  release + social post — see user context).
**Acceptance (rung 6):** installed build launches and does the pillar-1 core
tasks.
**Gating:** signing keys / release creds (user). Pushing/publishing is an
explicit user ask, never autonomous.

### M7 — GUI smoke-test harness (removes the "needs a human to click" blocker)
**Objective:** automate rung-5 so future sessions can self-verify the GUI.
**Tasks:**
- Stand up a Tauri/WebView2 UI-automation path. Options to evaluate: a
  Playwright-driven harness against the Vite dev server (`localhost:5173`) for
  pure-frontend render checks (mount each panel, assert no error boundary / no
  console error); or `tauri-driver` + WebDriver for full-app. Start with the
  Vite-dev Playwright approach — it catches lazy-chunk render errors (e.g. the
  Security tabs, the browser-panel tab strip) without a device.
- Add an `npm run smoke` that mounts each security tab + the mirror panel and
  asserts clean render; wire into the verification gate for UI-touching changes.
- If this works, capture it as a project `run` skill
  (`.claude/skills/<name>/SKILL.md`) so it's the repo's verified launch path.
**Acceptance:** `npm run smoke` renders every new panel headlessly, 0 errors.
**Gating:** none (this is the thing that *removes* a gate).

---

## 5. Fast status board (update as you go)

| Pillar | Built | Compile-green | Boots live | GUI-verified | Real-input verified |
|---|---|---|---|---|---|
| Core SW engineering | ✅ | ✅ | ✅ | ⬜ (M7) | partial |
| AI models (MiMo/Qwen) | catalog ✅ | ✅ | ✅ | ⬜ | ⬜ (M1) |
| iOS mobile dev | ✅ | ✅ | ✅ | ⬜ | ⬜ (M2, needs XR) |
| Android mobile dev | pre-existing | ✅ | ✅ | ⬜ | ⬜ (M3) |
| Security/auditing | ✅ (wired) | ✅ | ✅ | ⬜ | ⬜ (M4) |
| Release/packaging | ⬜ | — | — | — | ⬜ (M6) |

Legend: ✅ done · ⬜ not yet · "—" n/a.

---

## 6. Appendix — key file map (for the context-less agent)

- Backend composition root / command registry: `src-tauri/src/lib.rs`
- Backend state: `src-tauri/src/state.rs`
- Rust command adapters: `src-tauri/src/application/commands/*.rs`
- Rust domain logic: `src-tauri/src/domain/<ctx>/`
- iOS mirror: `src-tauri/src/domain/mobile/coredevice/`
- Mobile static audit engine: `src-tauri/src/domain/mobhunt/`
- Mobile jailbreak/Frida ops: `src-tauri/src/domain/sentinel/`
- Frontend security panels: `src/components/security/`
- Frontend adapters: `src/infrastructure/<ctx>/Tauri*.ts`
- Frontend interfaces: `src/domain/<ctx>/I*.ts`
- Model capabilities/catalog: `src/model_capabilities.ts`
- Architecture rules: `ARCHITECTURE.md`
- Protocol reference (gitignored): `.reference/{idevice,pymobiledevice3}/`
