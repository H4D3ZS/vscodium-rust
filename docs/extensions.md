# Extensions

Executable extensions are **`.rs-vsix`** packages: a zip of **Rust source** (a Cargo package using `crates/extension-sdk`) plus `extension.toml`. The IDE builds it locally with your `cargo` after you approve it, then runs it as its own sandboxed process (`crates/ext-host`). It is never a prebuilt binary, so the ABI always matches and you can read the code. There is no JavaScript runtime and no WASM. Porting a VS Code extension (works with any AI coding agent): [porting-extensions.md](porting-extensions.md).

## Write one

1. Copy `examples/hello-extension-rs`. Entry point:

```rust
use extension_sdk::{extension, Context, Level};

#[extension]
fn activate(ctx: &mut Context) -> Result<(), String> {
    ctx.command("hello.say", "Say hello", |api| api.notify(Level::Info, "hi"))?;
    ctx.status_item("hello.status", "Hello", Some("running"))
}
```

2. Fill in `extension.toml` (`id`, `version`, `publisher`, `bin` = the binary's name, `capabilities`, `activation_events`). Leave `sha256` as a placeholder.
3. `cargo xtask pack-extension <dir>` writes `<id>-<version>.rs-vsix` with the source-tree `sha256`.
4. Install it into `<config dir>/vscodium-rust/extensions/<id>/` (or put the source in `<workspace>/.vscodium/extensions/<id>/`). Open the Extensions panel, `.rs-vsix` category, read the source path and capabilities, and approve.

Never print to stdout (it is the IPC channel); use `eprintln!`.

## Capabilities

Always available: commands, status bar items, notifications (capped).

| Capability | Grants |
|---|---|
| `workspace-read` | `api.read_file(path)`; workspace-relative paths, 8 MiB max |
| `workspace-write` | `api.write_file(path, data)`; never `.git`, `.vscodium`, `.vscode`, `.cursor`, `.kiro`, `.claude`, `.agent` |
| `settings-read` | `api.setting(key)`, read-only |
| `language-features` | `ctx.on_complete`, `ctx.on_hover`, `api.publish_diagnostics` |
| `http` | `api.http_get(url)`, performed by the IDE through `safe_fetch` (SSRF guard, host approval) |

## Protocol

`crates/extension-protocol`: postcard frames (`u32` LE length + body) over the child's stdin/stdout. The extension sends `Hello{version}` first; the host answers `Welcome` or `Reject`. Then both sides send `Req{id, Call}` and answer `Res{id, Reply}`. Per-request timeout 5 s; a timed-out or crashed extension is restarted with exponential backoff and disabled after 3 crashes.

## Security model

- Nothing is built or run before you approve the exact source tree (`sha256`), its declared capabilities and its path. Building runs `build.rs` and proc-macros, so it happens on a verified copy in a per-hash cache dir, with a scrubbed environment and a 10 minute limit.
- The `sha256` is rechecked at install, load and build; a mismatch refuses.
- Workspace-local extensions never run until approved; approval is bound to the manifest hash, and agents cannot write `.vscodium/` without approval.
- Process sandbox (same for all extensions): no network, no file writes, no reads of your home directory. Files, settings and network are reached only through the IPC API, where capabilities are checked.
  - macOS: seatbelt via `sandbox-exec`. Linux: Landlock (filesystem and TCP); seccomp is not applied yet. Windows: not sandboxed yet (AppContainer is not implemented).
  - Where the OS cannot sandbox, the panel says so and you must explicitly allow running unsandboxed.
- Limits: the process environment is empty; replies and files are size-capped; crash isolation per extension.
- Caveat: the macOS profile is `allow default` plus denies, so Mach and process operations are not restricted.

## VS Code compatibility

| Tier | Scope | Status |
|---|---|---|
| 1 | Data contributions from Open VSX | Color themes, snippets and language configuration are available. Icon themes, TextMate grammars and keybindings remain pending. |
| 2 | LSP-based language extensions | Enabled extensions can register file associations. The IDE launches an extension server after approval. |
| 3 | Optional `deno_core` JS host | later |

Open VSX browse, search and download exist today (Marketplace and Installed categories); they load no extension code. Extensions whose logic uses the `vscode` API are ported to `.rs-vsix`.

### Color themes

Install a color theme from Open VSX and select it in **Settings → Appearance**. The Rust loader applies workbench colors, editor text and selections, and generic syntax colors that match the native tokenizer. It accepts JSON and JSONC, including relative theme includes, and restores the selected theme at startup. Disabled or removed themes fall back to the default palette. Language-specific TextMate selectors, icon themes and plist token palettes remain pending.

### Snippets

Enabled Open VSX and legacy-cache extensions can contribute JSON or JSONC snippets. The editor matches language-scoped and global snippets in autocomplete and expands numeric placeholders on selection. Changes to installed extensions refresh the snippet list. Snippet variables and transforms remain pending.

### Native ports

These are available with the IDE and require no extension installation.

| Port | What is available | Remaining compatibility |
|---|---|---|
| Dark Modern, Light Modern, Dracula, Nord | Built-in palettes mapped from the upstream themes. Open **Settings → Appearance** and select the familiar theme name. | The native tokenizer uses generic syntax roles. Language-specific selectors and full upstream UI color coverage are pending. |
| Catppuccin | The Latte, Frappé, Macchiato and Mocha palettes are mapped to the native editor and workbench. | VS Code extension configuration and accent customization are pending. |
| One Dark Pro | Standard, Darker, Flat and Mix are available in Appearance. | The upstream extension's color-customization settings and other variants are pending. |
| GitHub Theme | Light Default and Dark Default are available in Appearance. | The classic, high-contrast, colorblind and dimmed variants are pending. |
| EditorConfig | Per-file tabs or spaces and indentation width, plus LF/CRLF, final newline and whitespace rules when saving. The Command Palette can generate a workspace `.editorconfig` without replacing an existing one. | Charset changes, numeric range globs, custom generation templates and config-file completions remain pending. |
| Sort Lines | Select multiple lines and run a **Sort Lines** command from the Command Palette. Ten commands retain the upstream IDs. Each edit is undoable. | Locale-sensitive case-insensitive and natural ordering, shuffle and the extension's three selection settings are pending. |

The source revisions and licenses are recorded in [NOTICE](../NOTICE). The Sort Lines port tests its commands against the upstream input and output fixtures.

### Core developer workflows

#### Language servers

Open **Settings → Advanced → Language Servers** to see the detected commands. Servers start when you open a matching file. File associations preserve the language ID for each dialect, so JS and JSX can share a server with TypeScript while retaining their own document language.

| Files | Server | Live smoke coverage |
|---|---|---|
| Rust | `rust-analyzer` | Hover, definition and diagnostics after editing |
| C, C++, Objective-C, Objective-C++ | `clangd` | Open, edit, save and reopen for C |
| TypeScript, TSX, JavaScript, JSX | `tsrs`, `tsgo` or `typescript-language-server` | Diagnostics after editing in each dialect with all three servers |
| Python | `ty`, `pyright-langserver` or `pylsp` | Diagnostics after editing with ty and Pyright |
| JSON, JSONC | `vscodium-json-ls` | JSONC diagnostics and shared routing with JSON |
| YAML | `vscodium-yaml-ls` | Diagnostics after editing |
| CSS, SCSS, Less | `vscodium-css-ls` | Property completion in all three dialects |
| HTML | `vscodium-html-ls` | Tag completion |
| Go, Zig, Lua, shell scripts | `gopls`, `zls`, `lua-language-server`, `bash-language-server` | Discovery and routing |
| TOML, Markdown, Swift | `taplo`, `marksman`, `sourcekit-lsp` | Discovery and routing |

The four `vscodium-*-ls` binaries are written in Rust and built with the release packages. From a source checkout, `cargo xtask build-ls` stages them for the IDE. The other servers come from the application's executable search path or an approved extension. Some external servers have their own runtime dependencies. Capabilities vary by server. An enabled extension can associate additional filename suffixes and basenames.

The IDE prefers the Rust-based `tsrs` and `ty` when available. The legacy TypeScript wrapper needs a TypeScript version that ships `tsserver.js`. TypeScript 7 also has a standalone LSP implementation. [tsrs editor integration](https://github.com/oxc-project/tsrs/blob/main/docs/LSP.md) · [TypeScript wrapper setup](https://github.com/typescript-language-server/typescript-language-server#installation) · [ty editor integration](https://docs.astral.sh/ty/editors/)

GitLens views, Prettier formatting, full TextMate scoping and the remote extension host still need compatibility work. For Cargo and Laravel Run & Debug tasks, see [Rust and Laravel projects](rust-projects.md).

EditorConfig rules are resolved when opening or restoring a file. Save rules are reread when saving. Autosave preserves trailing spaces on the active row while you type. The [EditorConfig specification](https://spec.editorconfig.org/) describes the shared configuration format.
