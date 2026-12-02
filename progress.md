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
