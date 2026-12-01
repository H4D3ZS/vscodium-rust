---
name: port-vscode-extension
description: Convert a VS Code (JS) extension into a native .rs-vsix - Rust source using extension-sdk, built locally and run sandboxed. Checks the license, classifies the tier, maps vscode.* calls, verifies parity against the original, packs with cargo xtask pack-extension.
---

# Port a VS Code extension to `.rs-vsix`

A `.rs-vsix` is a zip of Rust source (Cargo package using `crates/extension-sdk`) plus `extension.toml`; the IDE builds it locally and runs it sandboxed. Docs: `docs/porting-extensions.md`, `docs/extensions.md`. Template: `examples/hello-extension-rs`.

## 1. License (required)

Read `package.json` `license` and LICENSE. Port only permissive licenses (MIT, Apache-2.0, BSD, ISC, MPL). GPL/AGPL, unlicensed or proprietary: stop and report. Keep the original copyright: copy `LICENSE`, add a `NOTICE` line naming upstream and version, record it in `PORTING.md`.

## 2. Read and classify

Read `package.json` (`main`, `activationEvents`, `contributes`) and the TS/JS `main` reaches; list every `vscode.*` use.

- Data only (themes, icon themes, grammars, snippets, language configuration, keybindings), no `main`: no port, tier 1 (Open VSX). Stop.
- Only launches a language server: no port, tier 2 (LSP). Stop.
- Logic in the `vscode` API: port it.
- Webviews, terminal API, debug adapters, SCM providers, notebooks: unsupported; port the rest and list these.

## 3. Scaffold

Copy `examples/hello-extension-rs`: `extension-sdk = "0.1"`, `#[extension] fn activate(ctx: &mut Context) -> Result<(), String>` in `src/main.rs`, and `extension.toml` (`id`, `version`, `publisher`, `bin`, `capabilities`, `activation_events`).

## 4. Map

| VS Code | SDK (`ctx: &mut Context`, `api: &mut Api`) | Capability |
|---|---|---|
| `commands.registerCommand` | `ctx.command(id, title, \|api\| ...)` | none |
| `window.show*Message` | `api.notify(Level::..., msg)` | none |
| status bar item | `ctx.status_item(id, text, Some(tooltip))` | none |
| completion provider | `ctx.on_complete(\|api, path, line, col\| ...)` | `language-features` |
| hover provider | `ctx.on_hover(\|api, path, line, col\| ...)` | `language-features` |
| diagnostic collection | `api.publish_diagnostics(path, diags)` | `language-features` |
| `workspace.fs` | `api.read_file` / `api.write_file` (workspace-relative) | `workspace-read` / `workspace-write` |
| `getConfiguration().get` | `api.setting(key)` | `settings-read` |
| `fetch` | `api.http_get(url)` | `http` |

Never print to stdout (IPC channel); use `eprintln!`. Declare only capabilities the code calls; no `http` unless the original used the network; never vendor secrets.

## 5. Build and verify parity

`cargo build --release` must pass. Record the original's outputs on fixture inputs (completion labels, hover text, diagnostics with positions, files written) in `parity/*.json`; add a test asserting the port matches. On a mismatch fingerprint the first differing item, fix the cause, re-run. Never edit recorded outputs to pass; list intended differences as divergent.

## 6. Package and report

Run `cargo xtask pack-extension <dir>` (writes the source `sha256`; re-pack after every change). Write `PORTING.md` (<= 60 lines): License, Ported, Unsupported, Divergent, and why each capability is needed.

## Rules

Minimal capabilities; no network by default; no secrets; no JS/TS in the output; never weaken a failing assertion; never port code whose license forbids it.
