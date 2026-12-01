# Progress

Updated: 2026-12-01

## State
- `main` = verified `unified`. Engine 1338 tests / 0 failed; native + 100 s soak green; 0 vulnerabilities in all lockfiles.
- Done: Tauri/React removed; state + agent-loop + device-panel splits; 15 OOM leaks + editor buffer leak fixed; ACP client/server; Lemonade local AI (AMD-first); editor LSP/ghost text/Cmd-K; Mermaid + JSON visual; bug-hunter harnesses behind scope guard; native RE workbench (IDA via idalib, Ghidra); kortex rewritten as MIT `crates/kortex-*`.

## In progress
- feat/wasm-extensions (branch name kept): JS extension host deleted; native `.rs-vsix` host (`crates/ext-host`, `extension-protocol`, `extension-sdk`, example, `cargo xtask pack-extension`, seatbelt/Landlock sandbox, porting kit). Gaps: Windows sandbox, Linux seccomp, build-time sandbox, status-bar rendering, settings source, Open VSX tiers 1-2 (other worker).
- feat/nav-watcher (editor navigation, line ops, file watcher) — last of parity batch 1.
- Next infra (after nav-watcher): one root Cargo workspace (single lockfile/target, deps built once) + split engine/src-native into per-feature crates (architecture-v2) for build parallelism; swap huacnlee cargo fork for kache.
- Soak a2 slope is load-sensitive (fails only when other builds run): switch to growth-per-iteration metric.
- Parity batch 2: git blame/conflicts/checkpoints, terminal split, then remaining backlog (extension host is now `.rs-vsix`, see below).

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
