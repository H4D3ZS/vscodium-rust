# Progress

Updated: 2026-12-02

## State
- `main` = verified `unified`. Engine 1338 tests / 0 failed; native + 100 s soak green; 0 vulnerabilities in all lockfiles.
- Done: Tauri/React removed; state + agent-loop + device-panel splits; 15 OOM leaks + editor buffer leak fixed; ACP client/server; Lemonade local AI (AMD-first); editor LSP/ghost text/Cmd-K; Mermaid + JSON visual; bug-hunter harnesses behind scope guard; native RE workbench (IDA via idalib, Ghidra); kortex rewritten as MIT `crates/kortex-*`.

## In progress
- feat/nav-watcher (editor navigation, line ops, file watcher) — last of parity batch 1.
- Next infra (after nav-watcher): one root Cargo workspace (single lockfile/target, deps built once) + split engine/src-native into per-feature crates (architecture-v2) for build parallelism; swap huacnlee cargo fork for kache.
- Soak a2 slope is load-sensitive (fails only when other builds run): switch to growth-per-iteration metric.
- Zero-JS: feat/vega-rust (port 50 Vega JS modules to Rust rules with parity fixtures, drop boa_engine), feat/wasm-extensions → now ".rs-vsix": Rust-source extensions built locally, native out-of-process host with versioned IPC + OS sandbox; porting kit converts JS .vsix to .rs-vsix.
- VS Code compat on Open VSX, after wasm-extensions merges: tier 1 data-only contributions (pure Rust .vsix loader) + tier 2 LSP-based extensions; tier 3 deno_core JS host later, optional, no webviews.
- Parity batch 2: git blame/conflicts/checkpoints, terminal split, then remaining backlog.

## Open issues
- Windows + real iPhone check of the split device panels (mirror, tap, start/stop, no stray processes).
- Emulator OSS repo (`~/Desktop/iphone-emulator-oss`, rax + vphone-cli, MIT): owner to confirm Hexagon provenance, `rax-vphone-boot` command/target, toolchain pins.
- GitLab still holds the SSH-password commit; owner to delete or replace.

## Next action
Parity ports from the React backlog: debugger (DAP), editor navigation, file watching, git tools, terminal split.

## fix/security-wiring (S1+S2+S3 wired end to end)
- Approval hook registered at startup (`UiApprovalHook`) into the `tool_permission_request` prompt; auto mode allows ordinary web hosts (SSRF/TLS still enforced), secret-file and workspace-skill approvals always ask; no UI attached fails closed with a message.
- `hard_policy_approval`: secret paths (also in shell argv), protected-path writes; prefetch skips gated calls; grep/search_files drop credential files; `allowed-tools` narrows per turn; tool results (built-in and MCP) redacted.
- llama.cpp pinned to b12893 with sha256 per asset (CUDA not pinned); settings: taint-guard toggle + approved web hosts list.
- Checks: engine lib 1321 passed, acp_server 2, src-native green, soak short ok, size/fn-length/rust-only ok, cargo audit 0 vulnerabilities (warnings only).
- Open: approved hosts are session-scoped; shell globs/indirection (`cat .e*`, `$(...)`) and `grep -r` in run_command are not detected.

## feat/vsx-lsp (Open VSX language servers, tier 2)
- New `crates/openvsx` (Open VSX search/metadata, platform `.vsix` with sha256 + size cap, safe extract, `contributes` + language-configuration parser, known-server registry `data/known-servers.json`, heuristics, approval store). Engine: `lsp/ext_servers.rs` feeds approved servers into `LspManager` (same `NativeLspClient`); editor comment toggling uses the extension's language configuration. UI: `src-native/src/panels/openvsx/` (one hook in extensions.rs).
- Real demo (ignored, network): rust-analyzer + sumneko.lua from Open VSX through `LspManager` (`cargo test --test openvsx_lsp -- --ignored --nocapture`).
- Gaps: TextMate grammars parsed but not rendered (no TextMate engine; tree-sitter stays primary); brackets/autoclose parsed, not wired (no editor consumer); clangd not auto-downloaded (PATH only); no signature (.sigzip) verification; snippets/configuration defaults parsed, not applied.

## chore/build-speed (baseline, 2026-12-02)
- Native LS: json/yaml/css/html all staged by `cargo xtask build-ls` (6 s warm). Old 30-min "timeout" was css-ls ignoring `--version` and blocking on stdin; fixed + check runs with stdin closed. html-ls verified over LSP (initialize, 138 completions, hover).
- huacnlee cargo fork: now fails `xtask` (E0463, rlib present in its own layout but not on rustc's search path). Stock cargo 1.100 works; this session uses it via a PATH shim + `CARGO_TARGET_DIR=~/Documents/vscodium-build/target-stock`.
- Baseline (stock cargo, empty target): push-main (engine lib + acp_server + src-native tests + gates) 415 s, target 7.3 GB. Fork cache: 55 GB. 27 Cargo.lock files.
- Fork uninstalled (owner OK), 55 GB cache deleted: free disk 11 GB -> 64 GB. Fork-only `build.gc` config removed.
- chore/root-workspace: root `Cargo.toml` (members crates/*, src-native, xtask; one [patch], one set of profiles), 27 lockfiles -> 7 (root + independent trees). Lockfile seeded from src-native's: +19 dev/test packages, 0 version changes. All 20 members + tests build from empty target in 119 s; `cargo test --workspace` 2182 passed / 0 failed in 53 s (push gate now runs this: 18 more crates covered). target 8.7-10 GB for everything vs fork's 55 GB.
- Ratchet scripts fixed for workspace-relative paths (fn-length was silently checking nothing). Baselines lowered: clippy engine 54->31, src-native 26->20; fn-allowlist src-native 119->110. core redact.rs clippy warning fixed.
- chore/fmt-gate: fmt ratchet was failing on main (push-main never ran fmt/clippy/fn-length). Formatted the 238 files whose hunks grew since the baseline (skipped 14 that would cross size ceilings, 5 that would push fns >100 lines): fmt baselines engine 2731->2344, src-native 940->631, core back to 0. push-main now runs all three ratchets for engine/src-native/core. Size ceilings lowered: app.rs 3740, run_configs.rs 952, titlebar.rs 748.
- kache 2.4.0 (global rustc wrapper, 20 GiB budget, ~/Library/Caches/kache). Fresh worktree, whole workspace + tests: 119 s cold (no cache) -> 66 s warm (72.6% of compile time from cache, restored as APFS clones; first build after a kache version change only fills the cache: 184 s). Remaining misses are our own crates (engine, vscodium_rust, test bins) -> crate split is the next lever. A fresh worktree needs `git submodule update --init --depth 1 third_party/craft-anything` (Cargo resolves it even with `craft` off).
- Removed 17 merged agent worktrees (5.6 GB) + merged local branches. Kept unmerged: feat/isentinel-mobhunt, 27 worktree-agent-* (Sept).
- chore/root-cleanup: root 47 -> 28 entries. Deleted .cursorrules, .mailmap (published two personal emails; GitHub ignores it), .pre-commit-config.yaml, .vscode, RELEASE_NOTES.md (Tauri era), Makefile (dup of xtask). Moved packaging -> packaging/ (deb staged by xtask for dpkg; rpm tarball now carries the whole workspace — it lacked Cargo.toml/third_party since the workspace change), tgrep/turbovec -> third_party/ (dropped ~230 unused upstream files: python bindings, benchmarks, CI), mobile-security-skills -> crates/engine/bundles/ (+ regression test), catalog -> crates/engine/data/, ARCHITECTURE.md -> docs/architecture.md, templates/extension-port -> docs/extension-port/. deb/rpm/Windows installer paths compile-checked only (no Linux/Windows here).
- chore/deadcode (3 parallel Sonnet workers + merge): -8.5k lines. Detector = pub items whose name occurs only at its definition (scratchpad find-dead.sh), iterated until empty; plus never-compiled files (cargo dep-info vs git, paths normalized) and a cfg(any()) test module. Deleted modules incl. module_registry (+ its fetch from the private SaaS repo), marketplace, skill_store, skill_audit, model_manager, antigravity_compat, lsp_catalog, mobile_toolchain, vcs/git.rs (GitManager), apex/hunt.rs, kortex-gac api.rs; all allow(dead_code) cleared. Docs removed: kortex-context-engine-plan, wake-up-runbook, mcp.md. 2205 tests pass. Baselines: fmt engine 2264, src-native 628; clippy engine 27; 16 size ceilings lowered.
- Disk lesson: 3 worker worktrees x ~18 GB + main target 46 GB filled the disk (167 MB free). Max 2 parallel cargo workers here, and remove worker worktrees right after merging.
- fix/path-confinement (security): three path guards let a model/agent leave the workspace. (1) agent file tools (validate_path_core): new files via `../x`, via a symlinked dir, and via a dangling symlink; (2) ACP fs (external agents): `link/../secret` (lexical `..` before symlink resolution); (3) Kortex VfsBridge: raw `starts_with` fast path, `../` read/write. All three now use one resolver, core_kit::resolve_within (canonicalize the longest existing prefix, lexical rest, refuse symlinks in the rest), with repro tests that failed before. The guard had had no live tests: its old tests were in a cfg(any()) module.
- fix/policy-paths (security): hard_policy missed `g/hooks/pre-commit` with `g -> .git` for a new file (agent could plant a git hook without a prompt); taint outside() over-tainted under a symlinked root. Both use core_kit::resolve_within now.
- chore/crate-terminal: first crate split. domain/terminal -> crates/terminal (shell, vt, session, stream; deps: core-kit, dirs), re-exported as engine::domain::terminal so no import paths changed. Deleted dead terminal/profile.rs (397 lines, nothing called it). Ratchets run for crates/terminal too (push-main, CI, CLAUDE.md).
- chore/crate-sentinel: process_ext (std half) and tool_paths moved into core-kit (re-exported at old engine paths; the tokio Command impl stays in engine). domain/sentinel -> crates/sentinel (5.9k), domain/mobhunt -> crates/mobhunt (4.8k; sentinel is only a dev-dep for one test fixture, so the two build in parallel). Both re-exported as engine::domain::{sentinel,mobhunt}. Engine baselines now fmt 2021, clippy 21, long fns 35.
- fix/sentinel-dedupe-aws: the FBH port (ssl_pin/deeplink/config_audit/webview/scan_common/api_validate in crates/sentinel) DUPLICATED mobhunt's existing, wired analysis::{ssl_pin,webview,deeplink,crypto} and validation::secret_verifier (which already live-validates google/stripe/firebase/slack/github/twilio). Those 6 sentinel modules were called by nothing = dead code; removed (-1942 lines). The one real gap — mobhunt's AWS was format-only — is filled: crates/mobhunt/src/validation/aws_sigv4.rs does live STS GetCallerIdentity via hand-rolled SigV4 (hmac+sha2, no SDK), reachable through MobHuntEngine::verify_secret when the value is "<access>:<secret>". AWS reference test-vector verified offline. Note: the FBH files reached github/main via an `git add -A` sweep during the mobile split — watch for worker files in the tree before committing.
- Next splits: mobile (7.4k; needs spawn_detached, which uses tokio — give mobile its own tokio dep), shell/editor engine (13k). Then: linker, build-doctor budget; feat/bounty-kb (PayloadsAllTheThings MIT, OWASP CheatSheets + EdOverflow CC BY-SA, HackTricks CC BY-NC + Galaxy no-license as user-fetched opt-in only).

## feat/bounty-kb (offline bounty knowledge base)
- `cargo xtask setup --only bounty-kb` (PayloadsAllTheThings, OWASP CheatSheetSeries, EdOverflow) and `--only bounty-kb-optin` (HackTricks CC BY-NC, Galaxy no licence; never part of a plain `setup`). Plain pinned fetches into gitignored `third_party/bounty-kb/`; pins + hashes in `third_party/bounty-kb.lock`.
- Engine: `domain/knowledge/bounty_kb/` (heading chunker, SQLite FTS5 index) + agent tool `search_bounty_kb` (fenced with `wrap_untrusted`, attributed, taints the run).
- Gaps: no UI search box (panel text inputs are routed through `app.rs`, which is at its size ceiling); only found from a source checkout, not packaged installs; opt-in fetch not run against the real repos (hashes are trust-on-first-use).

- Checks: `cargo test --workspace` 2207 passed / 0 failed / 14 ignored; size, rust-only, fmt/clippy/fn-length ratchets ok (baselines unchanged); cargo audit exit 0; gitleaks clean. Soak not run (no UI change).
- Next: orchestrator reviews and merges feat/bounty-kb.

## fix/responsive-layout + design-system kickoff (2026-12-02)
- Responsive: welcome screen stopped clipping its cards both sides on a narrow editor column (flex_wrap + min_w floors on the status-card row and two-column body; action rows truncate). Right-panel tab strip scrolls horizontally instead of crowding the utility icons. Builds on the earlier Flutter/waft size-class module `ui/responsive.rs`.
- Split 3 oversized files into focused modules: `ui/welcome_row.rs`, `ui/sidebar_dock.rs`, `panels/right_panel_header.rs`. welcome.rs 531->454 (off the allowlist now), workspace.rs 2007->1962, agent_studio.rs 1704->1666 (was already over its 2001/1697 ceilings on this branch — now honest + rustfmt-clean).
- Design system (architecture-v2, owner picked this track first, incremental green PRs): `ui/components.rs` gained `clickable_icon` — first interactive primitive (12px icon, hover-brighten, handler via cx.listener). Adopted in right_panel_header (6 sites, local helper removed) + agent_chat composer (2). Inventory: 28 files still hand-roll this pattern, 22 reimplement panel headers, 58 hand-roll cards, `components::icon_button` had 0 callers.
- Checks: src-native 271 tests pass; size/fmt(608)/clippy(20)/fn-length ok. Release binary built (91M). Branch `fix/responsive-layout` NOT pushed — held for owner visual check of the welcome/resize fix.
- Next (design-system, incremental): `panel_header`/toolbar component (22 sites) -> drive `card` adoption (58 sites) -> list-row, field. Then feature-crate splits (mobile 7.4k, shell/editor-engine 13k). State -> per-feature Entities (replace 62-field HadesNativeState) deliberately last.

## Editor boundary and file lifecycle

- Moved the document buffer, undo, selections, tokenization, completion and native LSP into `crates/editor`. The GPUI shell imports it directly. The engine keeps the previous public import as a re-export so existing engine consumers can migrate independently.
- Moved save, autosave and background formatting out of the application shell. Format results now target the original pane, path and document revision. If the document changes or closes before a format-on-save result arrives, the save is skipped. A disk conflict reported by the watcher blocks writes until resolved.
- Navigation uses the current document revision to update cursor and scroll state without copying the line snapshot. Disjoint edits refresh every affected row before the lexer resumes using cached state.
- The LSP transport limits frame sizes and outstanding requests, releases timed-out requests and unblocks waiting callers on EOF. Dropping a client reaps its child process.
- CI now initializes the pinned Craft submodule before Cargo runs. A fresh checkout reproduced the failure without it and resolved all 27 workspace members after initialization.
- macOS verification passed 2,229 workspace tests with 14 ignored, including live rust-analyzer hover, definition and diagnostics. All seven scenarios passed the 101-second release memory soak. All four release performance tests met their budgets. The 5,000-line editor benchmark completed 500 edits and undo in 1.43 seconds. Cargo audit returned no vulnerabilities and 15 allowed advisories.
- Workspace switching and closing still serialize tab paths without recording unsaved contents. Workspace and session ownership remains in `HadesNativeState`, and separate language-service paths remain in the engine and editor. GPUI rendering, Windows and Linux behavior, and hardware-dependent workflows still need live verification.

## Native color themes and Rust project tasks

- Enabled Open VSX color themes in Settings → Appearance through a shared Rust JSONC loader. It reads theme includes within the installed extension, maps generic token and workbench colors, restores the saved selection, and follows install, disable, enable and uninstall events.
- Replaced the VSCodium-only Cargo presets on external workspaces with project tasks. Laravel for Rust adds development, routes and declared frontend checks. Process tasks resolve executables, keep the project working directory and show output in the existing cancellable Terminal.
- The official Laravel CLI 0.3.0 was tested in an official starter checkout with stubbed child processes. It invoked `npm run dev` from the application root. The IDE tests also ran a real `cargo check` in a temporary project through the same native terminal runner.
- The locked workspace suite passed 2,236 tests with 14 ignored. Native formatting, Clippy, function length, file size and Rust-only checks passed.
- See [Rust and Laravel projects](docs/rust-projects.md) and [extensions](docs/extensions.md). Full Laravel services and interactive theme rendering need live verification. Individual executable extension ports, icon themes and TextMate grammar support remain open.

## Hand-ported themes and Sort Lines

- Eight palettes are built into the Rust theme catalog: Dark Modern, Light Modern, Dracula, Nord, and the four Catppuccin flavors. They resolve by their familiar names and stable IDs. Upstream MIT licenses and pinned source revisions are in NOTICE.
- Ten Sort Lines commands retain their upstream IDs and use the native editor's undoable line edit path. They passed the 40 pinned upstream fixture cases and a CRLF undo regression. Locale-sensitive ordering, shuffle, and the upstream selection settings remain pending.
- The locked workspace suite passed 2,239 tests with 14 ignored. Native formatting, Clippy, function length, file size, and Rust-only checks passed. Interactive palette rendering remains unverified.

## EditorConfig and more community themes

- Ported native EditorConfig rules for per-file indentation, LF/CRLF, trailing whitespace and final newlines. Save normalization runs after formatter edits, updates the in-memory buffer after a successful write and can be undone. Autosave preserves whitespace on the current row. The generate command uses the upstream ID and preserves existing configuration files.
- Hand-mapped One Dark Pro, Darker, Flat and Mix, plus GitHub Light Default and Dark Default. Pinned sources and original MIT notices are recorded in NOTICE.
- The locked workspace suite passed 2,243 tests with 14 ignored. Editor and native formatting, Clippy, function length, file size and Rust-only checks passed. EditorConfig charset, numeric range globs and config-file completions remain pending. The new palettes still need live GPUI review.

## Native language-server coverage

- File associations preserve TSX, JSX, JSONC, SCSS, Less, C and Objective-C document IDs. Related dialects share the same server process. Enabled Open VSX packages can contribute new filename associations, and launching their servers still requires approval.
- Added GPUI discovery for the native JSON and YAML servers alongside HTML and CSS. The workspace release packager builds and stages all four. TypeScript and Python discovery prefer the Rust-based tsrs and ty, with standalone and legacy alternatives where available.
- The LSP client uses the server's full or incremental sync mode, sends save notifications when requested, and releases documents after their last tab closes. A newer edit or save supersedes an older snapshot waiting on a background worker. The Problems panel reads all live server diagnostics.
- On macOS, 2,250 workspace tests passed with 14 ignored. Live checks covered rust-analyzer, clangd, the four staged Rust servers, tsrs, the TypeScript 7 native server, the TypeScript 6 wrapper, ty and Pyright. The editor CI job now runs the native server smoke test after staging. The macOS arm64 release bundle built successfully and contains the IDE and all four executable servers.
- The language coverage matrix is in [Extensions](docs/extensions.md#language-servers). Vue and Svelte need dedicated integration. Installer validation on Windows, Linux and universal macOS remains pending.

## GPUI terminal renderer and Rust harnesses

- The terminal now feeds PTY chunks to vte and keeps 10,000 history lines in a ring buffer. The native screen paints styled batches through a GPUI Element and caches shaped rows. Caller-owned colors come from the active IDE theme.
- The terminal view supports scrollbar dragging, mouse selection, clipboard shortcuts, history search, tab shortcuts and shell-controlled cursor shapes. The PTY receives the same row and column dimensions used to paint the grid.
- Added native terminal launchers for Codex, Goose, Grok Build and Codewhale. The ACP picker uses Rust executables for Goose, Grok Build, Codewhale, Basis and Codex through the cmux adapter. Users can still configure their own external adapters.
- A real shell PTY test verified interactive input, reported PTY dimensions, ANSI backgrounds, CJK characters and emoji width. Split panes, terminal-specific TOML settings and live frame-rate measurement are pending. See [the renderer and harness structure](docs/terminal.md).

## Terminal startup and chrome

- Native PTYs start with a blank grid and a distinct VSCodium Rust terminal identity. The shell owns the prompt. Shrinking a fresh viewport discards unused rows below the cursor and keeps the live prompt on screen.
- The terminal tabs use a single compact strip, with an explicit shell picker and a context footer that shows a shortened path. The terminal uses slightly larger grid text.
- A macOS zsh regression test seeded an Apple Terminal restore file and verified that opening the IDE PTY produced exactly one prompt, including after the first resize.

## Clean workbench launch

- Launching the app without a file or folder opens the default workbench with Explorer selected and the terminal and right sidebar closed. Startup leaves the saved workspace session available for an explicit reopen.
- An explicit folder restores its own session. An explicit file opens directly. Regression tests cover both paths and a plain launch with a saved Source Control and terminal layout.

## Ask, editor controls, and local note evidence

- Ask uses the selected chat and skips the workspace's saved agent turns. A reply containing only tool protocol produces a notice. Agent Stop interrupts the model request, and repeated identical file writes leave the file untouched and end a stalled run.
- Markdown opens in source mode. Editor and bottom-panel tabs scroll independently of their controls. Agent Edits compares the original and resulting snapshots, and reviewing an edit leaves the disk contents alone.
- Local Kortex Ask resolves explicit wikilinks within the workspace. The Rust graph collects note links and backlinks and resolves conventional Rust module declarations with source-line evidence.
- macOS checks passed 39 agent-loop tests, four note-graph tests, 20 native editor tests, 124 editor-core tests, and the native application build check. Live visual checks and live local-model verification remain pending.

## Incremental editor line updates

- Piece-table edits splice affected line strings and update offsets. GPUI consumes the delta for a single mutation and preserves the existing snapshot path for compound edits.
- The editor-core suite passed 126 tests and the native editor suite passed 21. The debug-build 5,000-line workload with 500 edits and undo completed in 2.11 seconds. The release build and live editor checks remain pending.

## Desktop launch hardening

- Paste now creates its own undo step and dismisses stale completions. Regular file saves stage bytes beside the destination, preserve permissions, and replace the file after the staged write succeeds. Unix hard links keep their shared inode. Save As uses an exclusive create so a newly created destination survives a concurrent save.
- Workspace sessions use atomic replacement and capped reads. Restoring a session keeps the selected tab when an earlier file disappears and clamps saved cursor and scroll positions to the current file. Dock sizes persist when their resize gesture ends.
- Native PTY input uses a bounded queue and a background writer. Submitting a terminal line sends one Enter, and a saturated input queue returns a visible error.
- The titlebar reserves space for macOS window controls and gives Quick Open more room at compact widths. Document controls scroll independently in the status bar.
- Moved the Git parsers and host metric display into focused modules with their existing APIs. A native regression test reads the status and log of a temporary Git repository.
- On Apple Silicon, 451 core, editor, terminal, and Open VSX tests passed, along with 58 focused native tests, six extension host and protocol tests, five find-and-replace integration tests, and one integration test covering the four staged language servers. One terminal library test was ignored. A live Qwen3 test passed both Ask streaming and a read-only Source Review with an exact source citation. Core, editor, and native formatting, the Rust-only gate, and the local dependency audit passed. The audit reported 16 informational warnings.
- Public release checks remain open. The existing disk image passes its checksum but contains only arm64. Its bundled app failed strict signature validation and Gatekeeper, and the Mac has no valid code-signing identity. The repository size gate flags six untouched files. Installer validation on Intel macOS, Windows, and Linux remains pending.

## Claude account profiles for ACP

- The external Claude Code agent can run under named account profiles. A profile is either a subscription config directory or the name of an environment variable that holds an API key, and its environment merges into the agent spawn. No key or secret is written to disk: an API profile stores only the variable name, read live at spawn time. Profiles live in `claude_profiles.json` beside `acp_agents.json`, with an active profile and an informational per-profile turn count.
- Usage-limit failover is off by default. When enabled, a turn that ends with a usage-limit error marks the active profile rate-limited for an hour, drops the session, and lets the next turn fail over to the next profile that is not limited. It only ever switches between credentials the operator already holds. A profile picker in the panel and built-in-engine failover remain follow-ups; profiles are configured through the JSON file for now.
- The engine module carries twelve tests covering environment generation, the no-secret-on-disk property, save and load round-trips, and opt-in rotation. The engine library passed 897 tests, with the one bundled-skills test failing only because its submodule is not fetched here. Size, Rust-only, formatting, function-length, and Clippy ratchets passed on the engine and native crates, and the dependency audit reported no vulnerabilities. The full workspace run passed 2,343 tests; its only failures were the un-fetched bundled-skills submodule and a warm-up-sensitive rust-analyzer language-server test that passed on a clean run.

## Native passive subdomain enumeration (recon)

- A new `recon` crate performs passive subdomain enumeration in pure Rust — a native subfinder. It fans out to keyless OSINT sources (crt.sh and CertSpotter certificate transparency, AlienVault OTX and Anubis passive DNS, HackerTarget, and the Internet Archive), each a small source whose response parser is a pure function unit-tested offline. The orchestrator does the concurrent HTTP fan-out, deduplicates, and keeps only hostnames that are the apex itself or a subdomain of it. Output is bounded and each response body is capped, so a hostile source cannot exhaust memory, and the generic client identifier never leaks operator identity.
- The agent reaches it through a new `recon_subdomains` tool, scope-guarded like the other web tools. Enumeration runs at the passive tier through the engagement guard's enumeration check, so a `*.example.com` entry authorizes enumerating the apex while an out-of-scope or missing domain is refused; no packets are sent to the target itself. No API keys are required for the current sources, and keyed sources (SecurityTrails, VirusTotal, Chaos) remain a later increment, as do the next tools in the kill chain (httpx probing, naabu port scan, a native nuclei template engine).
- The recon crate passes ten offline tests covering each source parser and the normalize-and-filter step, and the engine carries two tests for the scope authorizer. Size, Rust-only, formatting, function-length, and Clippy ratchets passed on the engine crate, and the recon crate is Clippy-clean. Live enumeration against a real domain is intentionally not exercised in tests, so the suite stays offline.
- Active probing follows. The same `recon` crate now exposes a native httpx (`recon::probe`), reached through a `recon_probe` agent tool at the active tier. It tries https then http, follows redirects with bounded concurrency, and reports status, final URL, page title, and server/content-type for each host. Its scope guard (`scope::probe_target`) keeps only hosts that pass the engagement's in-scope check and drops the rest, so an out-of-scope host in a bulk list is never probed; the probe count per call is capped. Both recon tools now route through a single slice-guard dispatch arm (`RECON_TOOLS` → `handle_recon_tool`), the same pattern the reverse-engineering tools use, so adding further recon tools no longer grows the central dispatcher. The recon crate passes eleven offline tests and the engine carries four scope-authorizer tests; size, Rust-only, formatting, function-length, and Clippy ratchets stay green.

## Native nuclei template engine (phase 1)

- A new `nuclei` crate begins a pure-Rust port of the nuclei scanner. The strategy is to port the engine and reuse the existing community templates as data — never rewriting them. Phase one models nuclei HTTP templates with serde (`Template`, `Info`, `HttpRequest`, `Matcher`, `Extractor`, and an and/or `Condition`), accepting both the modern `http:` and legacy `requests:` keys, and evaluates them against a response with no I/O. The matcher engine covers the `status`, `size`, `word`, and `regex` types with their `part`, `condition`, `negative`, and case-insensitive options; the extractor engine covers `regex` (with capture groups) and `kval` header lookups. Unsupported types such as `dsl` deserialize but evaluate to a non-match, so loading a full template set never panics.
- The model and engines are pure and offline, exercised through JSON fixtures that share the templates' field shapes, so the suite needs no network and no YAML dependency yet. The crate passes ten tests and is Clippy-clean, and the size and Rust-only gates pass. HTTP execution, a YAML loader, the scope-guarded `nuclei_scan` agent tool at the intrusive tier, and fetching the template corpus through xtask are the next phases.
