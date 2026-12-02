# Convert this VS Code extension into a vscodium-rust `.rs-vsix` (Rust source)

You are an AI coding agent. Follow these steps in order. Do not skip the license or parity steps. References in the vscodium-rust repo: `docs/porting-extensions.md`, `docs/extensions.md`, `crates/extension-sdk` (API), `examples/hello-extension-rs` (template).

A `.rs-vsix` is a zip of Rust source (a Cargo package depending on `extension-sdk`) plus `extension.toml`. The IDE builds it locally and runs it as a sandboxed process.

## 1. License check (required)

- Read `package.json` `license` and the LICENSE file. Port only if the license permits it (MIT, Apache-2.0, BSD, ISC, MPL). If it is GPL/AGPL, unlicensed or proprietary: STOP and say so in `PORTING.md`.
- Keep the original copyright and license in the port: copy `LICENSE`, add a `NOTICE` line naming the upstream project and version. Note the decision in `PORTING.md`.

## 2. Read the original

- Read `package.json`: `main`, `activationEvents`, every key under `contributes` (commands, configuration, languages, grammars, themes, snippets, keybindings).
- Read all TS/JS sources `main` reaches. List each use of the `vscode` API.

## 3. Classify the tier

- Only data contributions (themes, icon themes, grammars, snippets, language configuration, keybindings), no `main`: check the native compatibility list. For a requested built-in color theme, hand-map the upstream palette in `src-native/src/theme_ports.rs`, preserve a stable ID and record the license. Supported Open VSX data contributions can also be imported.
- Only starts a language server: STOP. Tier 2 (LSP). Check the server is declared or bundled; say so in `PORTING.md`.
- Logic in the `vscode` API: continue. When an editor operation needs an API the SDK lacks, consider a native workbench command and preserve the upstream ID when the behavior matches.
- Webviews, terminal, debug adapters, SCM providers, notebooks: unsupported. Port the rest and list them.

## 4. Scaffold

Copy `examples/hello-extension-rs`. Keep `extension-sdk = "0.1"`, `src/main.rs` with `#[extension] fn activate(ctx: &mut Context) -> Result<(), String>`, and `extension.toml` (`id`, `version`, `publisher`, `bin` = the binary name, `capabilities`, `activation_events`).

## 5. Port each feature

| VS Code | SDK (`ctx: &mut Context`, `api: &mut Api`) | Capability |
|---|---|---|
| `commands.registerCommand` | `ctx.command(id, title, \|api\| ...)` | none |
| `window.show*Message` | `api.notify(Level::Info\|Warning\|Error, msg)` | none |
| status bar item | `ctx.status_item(id, text, Some(tooltip))` | none |
| completion provider | `ctx.on_complete(\|api, path, line, col\| Vec<CompletionItem>)` | `language-features` |
| hover provider | `ctx.on_hover(\|api, path, line, col\| Option<String>)` | `language-features` |
| diagnostic collection | `api.publish_diagnostics(path, Vec<Diagnostic>)` | `language-features` |
| `workspace.fs` | `api.read_file(path)` / `api.write_file(path, data)` (workspace-relative) | `workspace-read` / `workspace-write` |
| `getConfiguration().get` | `api.setting(key) -> Option<String>` | `settings-read` |
| `fetch` / http | `api.http_get(url)` | `http` |

Never print to stdout (it is the IPC channel); use `eprintln!`.

## 6. Capabilities: minimal

List only capabilities the code calls; re-check at the end and remove unused ones. No `http` unless the original made network requests. Never copy secrets, tokens or API keys into the repo.

## 7. Build and verify parity (required)

1. `cargo build --release` must succeed.
2. Create fixture files covering each feature (at least 3 inputs per provider).
3. Run the ORIGINAL extension on them and record its outputs in `parity/*.json`: completion labels and insert text, hover text, diagnostics (line, column, severity, message), files written by commands.
4. Add a test that runs the port's handlers on the same inputs and asserts equality.
5. On a mismatch, fingerprint the FIRST differing item (feature, input, field, expected, actual), fix the cause, re-run. Never edit recorded outputs to pass; list intended differences as divergent.

## 8. Package

Run `cargo xtask pack-extension <dir>` from the vscodium-rust repo. It writes `<id>-<version>.rs-vsix` with the source-tree `sha256` in `extension.toml`. Re-pack after every source change.

## 9. Report

Write `PORTING.md` (at most 60 lines): **License** (upstream, license, attribution kept), **Ported** (feature, how), **Unsupported** (feature, reason, alternative or "not yet"), **Divergent** (feature, first difference, why accepted), and the capabilities requested with the reason for each.

## Hard rules

- Request no capability beyond what the code uses.
- No network unless the original needed it.
- Never vendor secrets or credentials.
- Do not add JavaScript or TypeScript to the output.
- Do not weaken or delete a failing parity assertion.
- Do not port code whose license forbids it.
