# Progress

Updated: 2026-12-01

## State
- `main` = verified `unified`. Engine 1248 tests / 0 failed; native + 100 s soak green; 0 vulnerabilities in all lockfiles.
- Done: Tauri/React removed; state + agent-loop + device-panel splits; 15 OOM leaks + editor buffer leak fixed; ACP client/server; Lemonade local AI (AMD-first); editor LSP/ghost text/Cmd-K; Mermaid + JSON visual; bug-hunter harnesses behind scope guard; native RE workbench (IDA via idalib, Ghidra); kortex rewritten as MIT `crates/kortex-*`.

## In progress
- Security fixes S1 (workspace trust), S2 (auto mode + injection), S3 (exfil/secrets/supply chain) MERGED to unified (engine 1309/0). Push held until fix/security-wiring lands (approval hook fails closed otherwise).
- fix/security-wiring: register approval hook into the UI flow, hard-policy hook, shell/grep secret bypasses, allowed-tools enforcement, tool-result redaction, llama.cpp pinning, settings toggles.
- feat/cybersec-skills: 9 vetted packs as pinned, sparse, hash-locked submodules (claude-red minus malware-dev; mukul975 ~300 allowlist); compact skill search instead of a giant catalog.
- feat/craft-anything: finishing (rustc SIGBUS rerun, build-size numbers).
- Build-cache fix: replace huacnlee cargo fork with kache after workers finish.
- Parity batch 1 (daily-driver blockers): feat/debugger (DAP client + panel), feat/nav-watcher (navigation, line ops, file watcher). Next batch: git blame/conflicts/checkpoints, terminal split, Deno extension host.
- Owner direction: finish everything first, then the Mac smoke test and dogfooding ("make it better time by time").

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
