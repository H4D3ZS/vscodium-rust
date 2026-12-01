# Progress

Updated: 2026-12-01

## State
- `main` = verified `unified`. Engine 1248 tests / 0 failed; native + 100 s soak green; 0 vulnerabilities in all lockfiles.
- Done: Tauri/React removed; state + agent-loop + device-panel splits; 15 OOM leaks + editor buffer leak fixed; ACP client/server; Lemonade local AI (AMD-first); editor LSP/ghost text/Cmd-K; Mermaid + JSON visual; bug-hunter harnesses behind scope guard; native RE workbench (IDA via idalib, Ghidra); kortex rewritten as MIT `crates/kortex-*`.

## In progress
- craft-anything native integration (`feat/craft-anything`).
- OWASP GenAI audit: LLM Top 10 2026, Agentic Top 10 2026, Agentic Skills Top 10 mapped to our agent, skills, retrieval, ACP, YOLO. Fixes follow, plus an OWASP-based "LLM/agentic app hunting" pack (CC BY-SA, attribution).
  - `fix/agency-injection`: auto mode stays default-on but is user-only; unknown/MCP tools Dangerous + namespaced; all tool/rules/brief/retrieval text fenced; Kortex retrieval moved out of the system role; taint guard; run budgets. Open: UI setting for `auto_mode_taint_guard` (env `KORTEX_AUTO_TAINT_GUARD=0` for now), hard-policy hook `ToolInvoker::hard_policy_approval` awaits the path-deny-list worker.
- Build-cache fix: replace huacnlee cargo fork with kache; profiles set in `.cargo/config.toml`.

## Open issues
- Windows + real iPhone check of the split device panels (mirror, tap, start/stop, no stray processes).
- Emulator OSS repo (`~/Desktop/iphone-emulator-oss`, rax + vphone-cli, MIT): owner to confirm Hexagon provenance, `rax-vphone-boot` command/target, toolchain pins.
- GitLab still holds the SSH-password commit; owner to delete or replace.

## Next action
Parity ports from the React backlog: debugger (DAP), editor navigation, file watching, git tools, terminal split.
