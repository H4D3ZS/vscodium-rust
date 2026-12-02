# Contributing to VSCodium-Rust

Thanks for your interest. This is a local-first, agentic IDE with a native
GPU-accelerated UI. Contributions are welcome — please read this first so your
change lands quickly.

By contributing you agree your contributions are licensed under the repository's
[MIT License](LICENSE). (The `kortex/` submodule is AGPL-3.0 and lives in its own
repo — contribute there for that code.)

## The product: `src-native` (gpui)

The shipping IDE is **`src-native/`** — a pure-Rust, GPU-accelerated shell built
on `gpui-kit`, binary `vscodium-rust`. It consumes the engine crate in
`crates/engine/` (package `engine`) as a **library**: the Rust `domain/` layer,
with no Tauri, WebView, or JS toolchain. gpui panels call `domain::*` directly.

## Build & run

```bash
# the native IDE
cd src-native
cargo build            # debug
cargo run              # launch it
cargo build --release  # optimized (thin LTO)
```

Requires a recent stable Rust toolchain and a Vulkan-capable GPU. Local AI is
optional at build time (it connects to a local Lemonade/Kortex endpoint at run
time).

## The verification gate (run before every PR)

Keep `main` green. One logical change per PR.

```bash
cd src-native
cargo fmt --all            # formatting
cargo clippy --lib -p vscodium-rust    # must be warning-clean
cargo check                # types line up
cargo test --lib           # unit tests (currently 161, all green)
```

The domain lib must also stay clippy-clean in the configuration the product uses:

```bash
cd crates/engine
cargo clippy --lib
```

**Both crates are warning-clean today — keep them that way.** Fix correctness and
performance lints in code; only `#[allow]` a lint when it's genuinely idiomatic
(see the documented allow blocks in `src-native/src/lib.rs` and
`crates/engine/src/lib.rs`), with a one-line rationale.

## Responsiveness rules (hard requirement for a UI)

The UI thread must never block on I/O. Any git/process/network/filesystem/LSP
call triggered from a panel or key handler runs on a background thread, with the
result applied back on the UI thread. Established patterns to copy:

- git: `panels::scm::scm_run_async` + `ScmState::apply_snapshot`,
- search: `SearchState::compute_search` / `compute_replace` on the executor,
- LSP (hover/definition/format/references/completions): spawn an OS thread,
  deliver via a `oneshot` channel, apply in `update_in`.

A new feature that blocks the UI thread will be asked to change before merge.

## Commit & PR conventions

Start from the GitHub default branch and use a topic branch for each change.
Use `fix/` for regressions, `feat/` for features, and `release/` for packaging.
Publish the branch, then open a pull request to `main` for review and CI.

```bash
git fetch origin main
git switch -c fix/short-description origin/main
# Commit the change and run the relevant checks.
sh scripts/push-branch.sh
```

Use `sh scripts/push-branch.sh github` if your GitHub remote is named `github`.
The `website` branch is the separate GitHub Pages source.

- Conventional commits: `feat(scope): …`, `fix(scope): …`, `perf(…)`, `docs(…)`,
  `chore(…)`, `test(…)`.
- Describe *what* and *why*; link any issue.
- Include the verification-gate output (or confirm it's green) in the PR.
- Don't commit build artifacts, model files, logs, or secrets (see
  `.gitignore`). Never commit private keys or tokens.

## Reporting bugs & security issues

- Bugs / features: open a GitHub issue with repro steps and your platform.
- **Security vulnerabilities: do not open an issue** — follow
  [SECURITY.md](SECURITY.md).

## Code of Conduct

Participation is governed by [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).
