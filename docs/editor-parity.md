# Editor parity (native gpui editor)

Engine code lives in `crates/engine/src/domain/shell/editor_engine/` (testable with
`cargo test --lib editor_engine`). The gpui shell is in
`src-native/src/{editor,state,app.rs,ui/inline_edit.rs}`.

| Feature | Status | Where / how |
|---|---|---|
| LSP handshake | OK | `lsp/client.rs`: `initialize` response awaited before `initialized`; document notifications sent early are queued and flushed in order; requests fail fast while starting instead of blocking; server-to-client requests (`workspace/configuration`, `registerCapability`, ...) are answered and no longer collide with our request ids; capabilities cover hover, definition, references, rename, code actions, formatting, symbols, signature help, completion. |
| didOpen / didChange | OK | `did_open` is idempotent (re-open becomes a resync); `did_change` is debounced 300ms from `AppState::sync_lsp_changes` (UI tick), runs on a worker thread, skips unchanged text, per-document versions are owned by the client. |
| Diagnostics (gutter, squiggles, problems) | OK | Push (`publishDiagnostics`) and pull (`textDocument/diagnostic`, run after each didChange and on `workspace/diagnostic/refresh`) share one parser; current rust-analyzer only answers pulls after open. Tick pulls diagnostics into the active tab and repaints on change. `editor/view.rs` draws wavy underlines (red/yellow/blue by severity), diagnostics grouped per row once per render and capped at 2000. URI decoding fixed (unix paths lost their leading slash, so published diagnostics never matched the open file); percent-encoding added. |
| Completion popup | OK | `completion_provider.rs`: `CompletionProvider` trait (`LspProvider`, extension host, `SnippetProvider`, `BuiltinProvider`), `merge_and_rank` (dedupe by label, fuzzy score, cap 60). Built-ins are used only when nothing else answered. Already runs off the UI thread (generation-counted). |
| Hover, go to definition | OK | Run on background threads (UI side was already async on `unified`); verified headless against rust-analyzer. |
| Signature help | PARTIAL | Capability advertised, no request/UI yet. |
| AI ghost text | OK | 350ms debounce after typing, local completion model through `domain::ai::inline_completion::ai_inline_completion` (loaded model only, never loads one). Stale answers dropped by generation + cursor check. Any edit clears the ghost. Tab accepts all, Cmd/Ctrl-Right accepts one word (`GhostText::split_next_word`), Esc dismisses. |
| Cmd-K inline edit | OK | Selection (or current line) + instruction go to `domain::editor::inline_edit::edit_selection` (model resolved by `lemonade::model_for_role_or_at(Edit)`); the answer is shown as a line diff in the overlay; Enter applies it as one undoable edit (refused if the range changed meanwhile, `EditProposal::is_stale`), Esc rejects. |
| Format on save, multi-cursor, folding, brackets, find/replace, minimap, sticky scroll | OK | unchanged. |
| Virtualised rendering | OK | Only the visible window is laid out. |

## Known gaps

- Signature help (above).
- Per-edit full-text rebuild in `OpenTab::sync_from_model` (`lines` is re-collected from the piece table on every keystroke) is untouched; a line-delta path is the next perf step.
- `render_active_editor_pane` and `render_monaco_line` are still long; only the squiggle logic was factored out (`text_run`, `squiggle_at`).
- The Cmd-K diff is a unified preview in the overlay, not an in-buffer inline diff.

## Verification

- Engine tests: `CARGO_TARGET_DIR=... cargo test --lib editor_engine`.
- Headless rust-analyzer: `lsp::client::tests::rust_analyzer_hover_definition_and_diagnostics` (skips when rust-analyzer is not on PATH).
- Inline completion / edit logic: `domain::ai::inline_completion` and `domain::editor::inline_edit` tests.
