# Progress

Updated: 2026-12-01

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

## feat/ls-css-html (native CSS/SCSS/Less + HTML language servers, no Node)
- `crates/ls-css` (bin `vscodium-css-ls`) and `crates/ls-html` (bin `vscodium-html-ls`, Emmet, `<style>` delegated in-process to ls-css). Now the DEFAULT servers for html/htm/css/scss/less (`BundledLspId::{Css,Html}`, `bundled_id_for_extension`, `resolve_launch` via next-to-exe or PATH, `detector.rs`). JSON stays on WebMarkup.
- Parsing: own tolerant scanner (structure/spans, never fails) + raffia 0.13 for strict CSS/SCSS/Less syntax errors. HTML: own tolerant parser with spans (html5ever drops positions).
- Data: CC0 MDN browser-compat-data + mdn-data (embedded TSV), descriptions written by us. Microsoft data files (CC-BY-SA prose) not used. See `crates/ls-css/data/README`, `docs/third-party.md`.
- Gaps: no Sass indented syntax, cross-file variable resolution, inline `style=""` attribute CSS, `href` path completion, entity completion, HTML range formatting, SCSS/Less semantic lint (unknown mixins, etc.).
- Next: have `cargo xtask setup` build both bins into `binaries/lsp/vscodium-{css,html}-ls/`.
