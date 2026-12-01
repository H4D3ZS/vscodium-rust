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
- feat/cybersec-skills: nine pinned, sparse, hash-locked cybersecurity skill packs (`cargo xtask setup --only cyber-skills`; 662 skills tagged offense/defense/audit/bounty/threat-model). Pack `allowed-tools`/`hooks`/`context` ignored; offensive skills get the scope rule; prompt catalog is tag counts + `search_skills` (about 120 tokens vs about 29,600 listed). Checks: xtask 7 tests, engine lib 1317 pass, acp_server 2 pass, src-native green, soak short green. Open: owner review of `xtask/data/skill-scan-allow.txt`; merge into `unified`.
- Build-cache fix: replace huacnlee cargo fork with kache; profiles set in `.cargo/config.toml`.

## Open issues
- Windows + real iPhone check of the split device panels (mirror, tap, start/stop, no stray processes).
- Emulator OSS repo (`~/Desktop/iphone-emulator-oss`, rax + vphone-cli, MIT): owner to confirm Hexagon provenance, `rax-vphone-boot` command/target, toolchain pins.
- GitLab still holds the SSH-password commit; owner to delete or replace.

## Next action
Parity ports from the React backlog: debugger (DAP), editor navigation, file watching, git tools, terminal split.
