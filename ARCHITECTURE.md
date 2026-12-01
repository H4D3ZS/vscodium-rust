# Architecture

The IDE is pure Rust: a native gpui shell (`src-native/`) on top of a
renderer-agnostic engine crate (`crates/engine/`, package `engine`). There is
no Tauri, WebView, or JS frontend. Dependencies point **inward only**:

```
src-native (gpui panels, state)  →  engine::domain  →  engine::infrastructure
```

| Layer | Path | Rule |
|-------|------|------|
| **shell** | `src-native/src/` | gpui UI. Calls `engine::domain::*` directly; never blocks the UI thread on I/O. |
| **domain** | `crates/engine/src/domain/` | pure logic + stateful services. No UI-toolkit imports. |
| **infrastructure** | `crates/engine/src/infrastructure/` | the only place that spawns processes, does HTTP / FFI / mmap, git2, tree-sitter. |

Engine code reaches the UI only through the `EventSink` trait
(`crates/engine/src/event_sink.rs`) or pollable buffers (`activity_log`,
`chat_stream_buf`, `pending_proposals`).

---

## Composition root

| Module | Role |
|--------|------|
| `crates/engine/src/state.rs` | `EditorState` — shared engine state. Async fields are `Arc<Mutex<…>>`, grouped into per-domain substructs (`state.ai`, `state.terminal`, …). Built headless via `EditorState::new_headless`. |
| `crates/engine/src/services.rs` | `AppServices` — the facade the native shell holds (`AppServices::init(config_dir)`). |
| `crates/engine/src/lib.rs` | module map + `shutdown()`, which stops the llama-server, KV-cache proxy, retrieval proxy and Akashic sidecar. |

---

## Engine bounded contexts (`crates/engine/src/`)

| Context | Path | What lives here |
|---------|------|-----------------|
| **AI / agent** | `domain/ai/` | `Sentient` autonomous loop, streaming, context budgeting, tool dispatch, task planner, workflow engine, verify (MCTS) harness, prompt templates |
| **Tools** | `domain/tools/` | tool implementations + the permission classifier (Safe / Dangerous) gate |
| **APEX / offensive security** | `domain/security/`, `domain/sentinel/`, `domain/mobhunt/` | specialist orchestrator, red-team scan engine, finding distiller, recon, binary analysis, mobile static audit. Analysis is `Safe`; execution stays `Dangerous`. |
| **Kortex services** | `kortex_gac/`, `kortex_kvcache.rs`, `kortex_retrieval.rs` (thin hosts over the `kortex-proxy` crate; the index lives in `kortex-aim`), `akashic.rs` | llama-server launcher, KV-slot cache proxy (:1537), in-process retrieval proxy (:1536, `kortex_retrieval::{start, stop, status}`), Akashic sidecar. Plain async fns — no UI coupling. |
| **Memory / indexing** | `domain/memory/`, `domain/indexing/` | `.aim` snapshot format, semantic slots, rayon/tree-sitter indexer, embedding index |
| **Editor / LSP / patching** | `domain/editor/`, `domain/shell/` | editor model, surgical SEARCH/REPLACE patch engine (`diffy`), shadow workspace, LSP routing, keybindings |
| **Version control** | `domain/vcs/` | git2 operations, savepoints / rollback |
| **Workspace / terminal** | `domain/workspace/`, `domain/terminal/` | project FS abstraction, settings, shell + VT emulation |
| **Mobile** | `domain/mobile/` | iOS simulator mirror (`ios_simulator`, `ios_stream`), CoreDevice mirror, IPA packaging, cloud builds, framework detection |
| **Extensions / marketplace** | `domain/extensions/`, `crates/ext-host/` | Open VSX theme/grammar data client, skill store, specs DB, native `.rs-vsix` extension host (sandboxed processes) |
| **Providers / services** | `domain/services/` | provider catalog, readiness, workflow, update check |
| **Web scanner** | `vega/` | crawler, injection host, fingerprint, alert model (Vega-derived, EPL) |
| **Compat shims** | `domain/compat/` | temporary re-exports during layer migration |

---

## Conventions

1. **Logic in `domain/`**, with `#[cfg(test)]` unit tests next to it. Shared state
   goes on the right `EditorState` substruct.
2. **No UI-toolkit imports in the engine.** Emit events through `EventSink`; take
   plain arguments (paths, URLs, `Option<Arc<dyn EventSink>>`) rather than a
   shell handle. The Kortex services show the pattern (`StartOptions`).
3. **Keep patches surgical** (`patch_engine` / `diffy`) — no full-file rewrites.
4. **Move files with `git mv`**; leave a one-line re-export shim in
   `domain/compat/` and delete it when the last caller moves.
5. **Dead code is deleted, not allowed.** The crates build without a blanket
   `#![allow(dead_code)]`; each remaining `allow` carries a justification.

### Verification gate (every commit)

```bash
cd src-native && cargo check && cargo test --no-run
cd crates/engine && cargo test --lib
```
