# Progress

Updated: 2026-12-01

## State
- `main` = verified `unified`. Engine 1248 tests / 0 failed; native + 100 s soak green; 0 vulnerabilities in all lockfiles.
- Done: Tauri/React removed; state + agent-loop + device-panel splits; 15 OOM leaks + editor buffer leak fixed; ACP client/server; Lemonade local AI (AMD-first); editor LSP/ghost text/Cmd-K; Mermaid + JSON visual; bug-hunter harnesses behind scope guard; native RE workbench (IDA via idalib, Ghidra); kortex rewritten as MIT `crates/kortex-*`.

## In progress
- craft-anything native integration (`feat/craft-anything`).
- OWASP GenAI audit done (0 items fully mitigated). Fixes in progress:
  - fix/workspace-trust: no code exec on repo open (repo mcp.json auto-start, ext-host script from workspace, ACP terminal/write hardening, unauth local MCP server).
  - fix/agency-injection: YOLO stays auto-on (user-only toggle, ends with the run; taint guard setting default on), unknown tools Dangerous, fence all untrusted text, kortex out of system role, taint gate, brief path traversal, budgets.
  - fix/exfil-secrets-supply: web_fetch SSRF/TLS/approval, secret redaction + env allowlist + keyring, skills hash lock + approval + allowed-tools, pinned runtime digests.
  - feat/owasp-ai-hunting: OWASP-based LLM/agentic hunting skill pack (CC BY-SA).
- Build-cache fix: replace huacnlee cargo fork with kache; profiles set in `.cargo/config.toml`.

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
