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

## feat/ls-json-yaml (native JSON + YAML language servers)
- New standalone crates (own lockfiles): `crates/schema-engine` (validation with byte spans for draft-04/06/07/2019-09/2020-12, tolerant JSONC parser, `$ref` registry, completion/hover, schemastore catalog snapshot, SSRF-guarded cached fetch, shared LSP loop behind feature `lsp`), `crates/ls-json` (`vscodium-json-ls`), `crates/ls-yaml` (`vscodium-yaml-ls`, saphyr-parser spans). `cargo xtask build-ls` stages both in `crates/engine/binaries/lsp/`.
- Engine: `lsp_native.rs` makes them the default for json/jsonc/yaml (router `launch_for_extension`, workspace candidates); json/jsonc removed from the Node-based WebMarkup mapping.
- Checks: JSON-Schema-Test-Suite subset 4939/4941 (2 need `$vocabulary`); real stdio session tests for both servers; 5 MiB JSON parse+validate 176 ms (release); clippy clean incl. too_many_lines; cargo audit 0 vulnerabilities on all three lockfiles; engine lib 1342 passed + 1 environmental failure (hermes-agent submodule not checked out in the worktree), acp_server 2, `src-native cargo check --tests` ok. Full `src-native cargo test` and soak not run.
- Open: gaps listed in the final report (YAML re-indent, JSON completion in empty file, `$vocabulary`, range formatting, code actions, `uniqueItems`/`contains` memory on huge arrays).
- Next action: wire `launch_for_extension` into the editor's per-file LSP start when the client lands.
