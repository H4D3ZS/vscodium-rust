# vscodium-rust architecture v2

Goal: a stable, maintainable gpui IDE. No OOM, small modules, every feature behind a trait.

## Hard rules (CI-enforced)

| Rule | Limit |
|---|---|
| File length | ≤ 500 lines (≤ 1000 only on the shrinking allowlist while a file is being split) |
| Function length | ≤ 100 lines (`clippy::too_many_lines`), aim for ≤ 50 |
| Unbounded buffers | none — every queue/log/cache uses `core::Capped*` |
| Cross-feature access | only through the feature crate's public trait/API, never its internals |
| Warnings | `cargo clippy -D warnings`, `cargo fmt --check` |
| Secrets | `gitleaks` on every push |

## Workspace layout

```
app/                 gpui shell (today: src-native)
  ui/                design system: theme tokens, components (button, tabs, list, popover…)
  panels/<feature>/  one folder per feature; a View over that feature's crate API
  state/             per-feature gpui Entities + app event bus (replaces state/mod.rs)
crates/
  core/        shared types, errors, config, event bus, Capped<T>, safe_io
  ai/          InferenceBackend trait: Lemonade (primary, AMD-first), UnslothMlx (Mac), LlamaCpp (fallback)
               agent loop split into plan / act / observe / verify steps; Tool trait + registry
  acp/         ACP client (host installed harnesses) + server (expose built-in agent)
  mcp/         MCP client for tool servers (OpenCyber)
  knowledge/   KnowledgeProvider trait: Akashic, Kortex retrieval, turbovec index
  editor/      document buffer, undo, cursor, tokenizer, LSP and completion providers
               headless crate, consumed directly by src-native
  terminal/    pty, vt parser, blocks
  vcs/         git
  search/      tgrep core
  devices/     Device + FrameSource traits: iOS sim, vphone, Android; frames via capped ring
  security/    SecurityTool trait: Apex, MobHunt, Sentinel, OpenCyber (scope guard shared)
  debug/       DAP client
  extensions/  native .rs-vsix host (crates/ext-host): extension source is built locally after user approval and
               run as a sandboxed child process (seatbelt/Landlock) speaking a versioned postcard IPC
               protocol (crates/extension-protocol) with capability gating; Rust SDK (crates/extension-sdk).
               Open VSX data tiers (themes/grammars/snippets, LSP) are planned on top; no JS, no WASM.
  extras/      browser, voice/TTS, ANE, Ghost, Hermes — each behind a cargo feature
mobile/        Flutter app (GPLv3), talks to the same backends over HTTP/ACP
```

Dependency direction: `app → feature crates → core`. Feature crates never depend on `app` or on each other's internals; shared contracts live in `core`.

The editor crate owns document revisions. Native formatting jobs carry the path,
editor pane, and revision of the document they started from. The native shell
applies the result only if that snapshot still exists. The engine re-exports
the editor crate for existing consumers of `engine::domain::shell::editor_engine`.

## State management

- One gpui `Entity` per feature model (editor, terminal, chat, devices…), not one 8k-line `AppState`.
- Features communicate through typed events on the core event bus.
- Background work returns results via channels drained on the UI tick; no per-frame cloning of large data.

## Migration order

1. `core` (Capped, safe_io, events, config) — extracted from existing helpers.
2. Split `app/state/mod.rs` (7.9k) into per-feature entities.
3. `ai`: split `autonomous_loop` (4.7k-line function) into step modules; backend trait.
4. `devices` + `security`: split `apex.rs` (7k), `mobile.rs` (3k).
5. Remaining oversized files, smallest-risk first; shrink the allowlist each PR.
6. Dead-code + duplicate removal on every step (rustc dead_code, cargo-machete).

Each step lands only when `cargo check`, clippy, tests and the memory soak test are green.
