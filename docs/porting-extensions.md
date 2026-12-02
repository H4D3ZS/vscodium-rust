# Porting a VS Code extension to `.rs-vsix`

Any AI coding agent can do the port: copy `docs/extension-port/AGENTS.md` into the extension's repo and point the agent at it. The agent converts a JS `.vsix` into **Rust source** packaged as a `.rs-vsix`. This page is the human version. SDK: `crates/extension-sdk`; protocol: `crates/extension-protocol`; see [extensions.md](extensions.md).

## Decision tree

1. **Only data contributions (themes, icon themes, grammars, snippets, language configuration, keybindings), no `main`.** For a built-in native theme, map the licensed upstream palette by hand into `src-native/src/theme_ports.rs`. Keep stable settings IDs, test key colors, and record the source revision and license in `NOTICE`. The Open VSX loader also handles supported data contributions.
2. **Starts a language server** (`vscode-languageclient`). No port. Tier 2 launches the server; make sure it is declared or bundled.
3. **Logic in the `vscode` JS API** (commands, providers, diagnostics, status bar). Port to a `.rs-vsix`.
4. **Needs webviews, terminals, debug adapters, SCM providers or notebooks.** Not supported (last table).

Color themes and approved language servers are available. Check [extension compatibility](extensions.md#vs-code-compatibility) for the status of other data contributions.

## License first

Only port an extension whose license permits it (MIT, Apache-2.0, BSD, ISC, MPL; check `package.json` `license` and the LICENSE file). Do not port GPL/AGPL code into a differently licensed package, or anything with no license or a proprietary one, without the author's permission. Keep the original copyright and license text in the port (`LICENSE`, plus a `NOTICE` line naming the upstream and version) and record the decision in `PORTING.md`.

## Workflow

1. **Check the license**, then **scaffold** from `examples/hello-extension-rs` (`extension-sdk = "0.1"`, a `main.rs` with `#[extension]`).
2. **Map the APIs** one feature at a time (table below).
3. **Build** with `cargo build --release` (the IDE builds it the same way after approval).
4. **Verify parity.** Run the original on fixtures and record its outputs (completion labels, hover text, diagnostics with positions, files written). Assert the port gives the same; on a mismatch fingerprint the first differing item and fix it first.
5. **Package.** `extension.toml` with only the capabilities used, then `cargo xtask pack-extension <dir>` (writes the source `sha256`).
6. **Publish** the `.rs-vsix`; users install it and approve the source, path and capabilities.

## API mapping

| VS Code | SDK (`ctx: &mut Context`, `api: &mut Api`) | Capability |
|---|---|---|
| `commands.registerCommand(id, fn)` | `ctx.command(id, title, \|api\| ...)` | none |
| `window.showInformationMessage` / `Warning` / `Error` | `api.notify(Level::Info \| Warning \| Error, msg)`; no buttons or return value | none |
| `window.createStatusBarItem` `.text` / `.tooltip` | `ctx.status_item(id, text, Some(tooltip))`; no click handler | none |
| `languages.registerCompletionItemProvider` | `ctx.on_complete(\|api, path, line, col\| Vec<CompletionItem>)` | `language-features` |
| `languages.registerHoverProvider` | `ctx.on_hover(\|api, path, line, col\| Option<String>)` | `language-features` |
| `languages.createDiagnosticCollection().set` | `api.publish_diagnostics(path, Vec<Diagnostic>)` | `language-features` |
| `workspace.fs.readFile` / `writeFile` | `api.read_file(path)` / `api.write_file(path, data)` | `workspace-read` / `workspace-write` |
| `workspace.getConfiguration().get` | `api.setting(key) -> Option<String>`; read-only | `settings-read` |
| `fetch` / `https.get` | `api.http_get(url)`; GET only, done by the IDE | `http` |

Paths are workspace-relative; `complete`/`hover` receive an absolute path. Do not print to stdout.

## Not supported

| VS Code feature | Alternative |
|---|---|
| Webviews, custom editors, tree views | not yet |
| Terminal API | not yet; use the built-in terminal |
| Debug adapters, `debug.*` | not yet; DAP adapters are built in |
| SCM providers | not yet; Git is built in |
| Notebooks | not yet |
| Events (`onDidChangeTextDocument`, file watchers), edits, code actions, definition/rename/format providers | not yet |
| Child processes, `process.env`, raw sockets | none; the process is sandboxed |
| `extensions.getExtension` and other extensions' APIs | none |
