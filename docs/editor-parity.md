# Editor parity (native gpui editor)

Editor code lives in `crates/editor/` and can be tested with `cargo test -p editor`. The GPUI shell is in
`src-native/src/{editor,state,app.rs,ui/inline_edit.rs}`.

| Feature | Status | Where / how |
|---|---|---|
| LSP handshake | OK | `lsp/client.rs`: `initialize` response awaited before `initialized`; document notifications sent early are queued and flushed in order; requests fail fast while starting instead of blocking; server-to-client requests (`workspace/configuration`, `registerCapability`, ...) are answered and no longer collide with our request ids; capabilities cover hover, definition, references, rename, code actions, formatting, symbols, signature help, completion. |
| Document synchronization | OK | The client negotiates full or incremental edits and sends save notifications when requested. Edits are debounced 300 ms and sent from a worker. Closing the last tab for a file releases the document on the server. |
| Diagnostics (gutter, squiggles, problems) | OK | Push (`publishDiagnostics`) and pull (`textDocument/diagnostic`, run after each didChange and on `workspace/diagnostic/refresh`) share one parser; current rust-analyzer only answers pulls after open. Tick pulls diagnostics into the active tab and repaints on change. `editor/view.rs` draws wavy underlines (red/yellow/blue by severity), diagnostics grouped per row once per render and capped at 2000. URI decoding fixed (unix paths lost their leading slash, so published diagnostics never matched the open file); percent-encoding added. |
| Completion popup | OK | `completion_provider.rs`: `CompletionProvider` trait (`LspProvider`, extension host, `SnippetProvider`, `BuiltinProvider`), `merge_and_rank` (dedupe by label, fuzzy score, cap 60). Built-ins are used only when nothing else answered. Already runs off the UI thread (generation-counted). |
| Hover, go to definition | OK | Run on background threads (UI side was already async on `unified`); verified headless against rust-analyzer. |
| Signature help | OK | Typing `(` or `,` requests a parameter hint from the active language server. Use Ctrl/Cmd+Shift+Space or **Trigger Parameter Hints** for a manual request. The hint highlights the active parameter and discards replies after the document or cursor changes. |
| AI ghost text | OK | 350ms debounce after typing, local completion model through `domain::ai::inline_completion::ai_inline_completion` (loaded model only, never loads one). Stale answers dropped by generation + cursor check. Any edit clears the ghost. Tab accepts all, Cmd/Ctrl-Right accepts one word (`GhostText::split_next_word`), Esc dismisses. |
| Cmd-K inline edit | OK | Selection (or current line) + instruction go to `domain::editor::inline_edit::edit_selection` (model resolved by `lemonade::model_for_role_or_at(Edit)`); the answer is shown as a line diff in the overlay; Enter applies it as one undoable edit (refused if the range changed meanwhile, `EditProposal::is_stale`), Esc rejects. |
| Find and Replace | Verified | Native text inputs support paste and selection. Enter and Shift+Enter move between matches. Replace and Replace All edit the document buffer, preserve CRLF, and each create one undo step. `cargo test -p vscodium-rust --test editor_find_replace` covers navigation, split panes, undo, and saving. |
| Format on save, multi-cursor, folding, brackets, minimap, sticky scroll | OK | Covered by the editor model and native workbench. |
| Virtualised rendering | OK | Only the visible window is laid out. |
| Incremental line updates | OK | Buffer edits splice affected rows into the line cache. The editor applies a single-edit delta and retokenizes until lexer state stabilizes. Compound edits use the full snapshot. |
| Closing editor tabs | OK | Dirty tabs prompt for Save, Don't Save, or Cancel in either editor pane. Bulk close asks for each dirty tab and Cancel stops the remainder. Save As for an untitled tab creates a new file. |

## Known gaps

- `render_active_editor_pane` and `render_monaco_line` are still long; only the squiggle logic was factored out (`text_run`, `squiggle_at`).
- The Cmd-K diff is a unified preview in the overlay, not an in-buffer inline diff.

## Verification

- Editor tests run with `cargo test -p editor`.
- Staged native servers are checked with `VSCODIUM_TEST_NATIVE_LSP=1 VSCODIUM_LS_OFFLINE=1 cargo test -p editor --test language_servers` after `cargo xtask build-ls`.
- Optional TypeScript and Python server tests use `VSCODIUM_TEST_WEB_LSP=1`. The servers must be on the executable search path. See the [language server matrix](extensions.md#language-servers).
- Headless rust-analyzer: `lsp::client::tests::rust_analyzer_hover_definition_and_diagnostics` (skips when rust-analyzer is not on PATH).
- Inline completion / edit logic: `domain::ai::inline_completion` and `domain::editor::inline_edit` tests.

## Local note evidence

Open a project or vault as the workspace and select **Ask** with local Kortex. A question such as `What connects [[Design note]] to [[src/lib.rs]]?` includes source excerpts, incoming and outgoing note links, and conventional Rust module declarations. Evidence includes workspace paths and line numbers. Use a path such as `[[docs/Design note]]` when multiple notes share a filename.

The Rust implementation reads bounded workspace files on demand and uses a Markdown parser and Tree-sitter. It implements a subset of Obsidian links and Graphify relationships. [Obsidian internal links](https://obsidian.md/help/links) · [Graphify](https://github.com/Graphify-Labs/graphify)

## Source Review

Choose **Source Review** in the built-in chat with a trusted workspace and local Kortex. Review one to three files with exact workspace-relative paths, for example `Review [[src/auth.rs#L20-L80]] and cite the relevant lines.` Use a range for larger files. The prompt states the actual line range included.

Source Review makes one request to a numeric loopback address. It blocks redirects and rejects tool replies. The mode reads selected source as evidence, excludes hidden and credential paths, and asks for file-and-line findings, remediation, and defensive verification checks.
