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

- feat/debugger: `crates/dap` (DAP client, adapters lldb-dap/CodeLLDB, debugpy, js-debug, delve, launch.json + substitution, per-entry approval) wired into Run & Debug panel, gutter breakpoints (persisted per workspace, conditions/hit counts/logpoints), stopped-line highlight, variables tree, watch, console REPL. Real lldb-dap e2e passes. Gaps: runInTerminal/startDebugging reverse requests (js-debug child sessions), preLaunchTask, hover eval, exception breakpoints UI.

## Open issues
- Windows + real iPhone check of the split device panels (mirror, tap, start/stop, no stray processes).
- Emulator OSS repo (`~/Desktop/iphone-emulator-oss`, rax + vphone-cli, MIT): owner to confirm Hexagon provenance, `rax-vphone-boot` command/target, toolchain pins.
- GitLab still holds the SSH-password commit; owner to delete or replace.

## Next action
Parity ports from the React backlog: editor navigation, file watching, git tools, terminal split.
