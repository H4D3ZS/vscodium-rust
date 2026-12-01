# Progress

Updated: 2026-12-01

## State
- `main` = verified `unified`. Engine 1248 tests / 0 failed; native + 100 s soak green; 0 vulnerabilities in all lockfiles.
- Done: Tauri/React removed; state + agent-loop + device-panel splits; 15 OOM leaks + editor buffer leak fixed; ACP client/server; Lemonade local AI (AMD-first); editor LSP/ghost text/Cmd-K; Mermaid + JSON visual; bug-hunter harnesses behind scope guard; native RE workbench (IDA via idalib, Ghidra); kortex rewritten as MIT `crates/kortex-*`.

## In progress
- feat/nav-watcher (parity #2/#3): back/forward history, line ops (move/copy/delete/join/indent/outdent/toggle comment), expand/shrink selection (LSP `selectionRange` + bracket/word fallback), reopen closed tab, tab drag-reorder, notify-based debounced watcher (ignores .git/target/node_modules + .gitignore, capped queues), incremental explorer refresh, clean-tab reload / dirty-tab conflict banner (keep mine / take theirs / compare), explorer drag-and-drop move with confirmation, watcher stopped on workspace switch, soak scenario `f`. Commands live in `src-native/src/commands/editor_nav.rs`. Gaps: bulk tab closes (Close Others/All/Right) are not remembered by Reopen Closed Tab; selection-range LSP call blocks up to 300 ms; line ops act on the primary cursor only.
- Security fixes S1 (workspace trust), S2 (auto mode + injection), S3 (exfil/secrets/supply chain) MERGED to unified (engine 1309/0). Push held until fix/security-wiring lands (approval hook fails closed otherwise).
- fix/security-wiring: register approval hook into the UI flow, hard-policy hook, shell/grep secret bypasses, allowed-tools enforcement, tool-result redaction, llama.cpp pinning, settings toggles.
- feat/cybersec-skills: 9 vetted packs as pinned, sparse, hash-locked submodules (claude-red minus malware-dev; mukul975 ~300 allowlist); compact skill search instead of a giant catalog.
- feat/craft-anything: finishing (rustc SIGBUS rerun, build-size numbers).
- Build-cache fix: replace huacnlee cargo fork with kache after workers finish.

## Open issues
- Windows + real iPhone check of the split device panels (mirror, tap, start/stop, no stray processes).
- Emulator OSS repo (`~/Desktop/iphone-emulator-oss`, rax + vphone-cli, MIT): owner to confirm Hexagon provenance, `rax-vphone-boot` command/target, toolchain pins.
- GitLab still holds the SSH-password commit; owner to delete or replace.

## Next action
Parity ports from the React backlog: debugger (DAP), editor navigation, file watching, git tools, terminal split.
