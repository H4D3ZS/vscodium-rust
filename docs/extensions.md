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
| 1 | Data only from Open VSX: themes, icon themes, TextMate grammars, snippets, language configs, keybindings (pure Rust `.vsix` loader) | planned |
| 2 | LSP-based language extensions, launched through the existing LSP client | planned |
| 3 | Optional `deno_core` JS host | later |

Open VSX browse, search and download exist today (Marketplace and Installed categories); they load no extension code. Extensions whose logic uses the `vscode` API are ported to `.rs-vsix`.
