# Editor parity (native gpui editor) - audit, work in progress

Status legend: OK = wired and working, PARTIAL = code exists but not wired or incomplete, MISSING.

| Feature | Status | Notes from the audit |
|---|---|---|
| LSP diagnostics (gutter marker) | PARTIAL | `NativeLspClient` stores `publishDiagnostics`, but `refresh_active_tab_diagnostics` is never called and `didChange` is never sent, so markers go stale. |
| Diagnostic squiggles | MISSING | `render_monaco_line` draws no inline underline; only a gutter marker. |
| Problems list | PARTIAL | Panel exists; fed from open tabs' `model.diagnostics`, which are not refreshed. |
| Hover | PARTIAL | Ctrl+H only, runs on the UI thread; no mouse-dwell hover. |
| Completion popup + keyboard nav | PARTIAL | Up/Down/Tab/Enter/Esc work; items come only from a hard-coded Rust list in `MonacoModel::insert_text`, not from LSP. |
| Signature help | MISSING | `HoverInfo.signature` is empty for LSP results. |
| Go to definition (F12) | PARTIAL | Works through `language_services`; blocking on the UI thread. |
| Find references (Shift+F12) | PARTIAL | Peek UI exists. |
| Rename (F2) | PARTIAL | Dialog + workspace-edit apply exist. |
| Code actions (Ctrl+.) | PARTIAL | Menu exists. |
| Format on save | OK | `format_on_save` preference, `format_active_tab`. |
| Multi-cursor | OK | Alt-click, add above/below, next occurrence, select all occurrences. |
| Folding | OK | `folding.rs`, gutter chevrons. |
| Bracket matching / colorization | OK | `bracket_pairs.rs`. |
| Find / replace | OK | `find_replace.rs`, find bar. |
| Minimap | OK | `minimap.rs`. |
| Sticky scroll | OK | `sticky_scroll.rs`. |
| AI ghost text (Tab) | PARTIAL | Rendering and Tab-accept exist; nothing ever produces a suggestion. |
| Cmd/Ctrl-K inline edit | PARTIAL | Overlay sends a chat prompt; no inline diff, no accept/reject. |
| Virtualized rendering | OK | Only a 50-line window is laid out. |

Build blockers fixed while auditing: `src-native/build.rs` referenced `winresource` on non-Windows hosts, and
`src-tauri/src/domain/ai/gpu_offload.rs` called an unimported `get()` on macOS.

This file is a checkpoint. The session was halted by a full disk before the rest of the work was done.
