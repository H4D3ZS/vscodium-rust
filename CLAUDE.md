# vscodium-rust — project instructions

Pure-Rust gpui IDE: local-first AI (Lemonade, AMD-first), ACP agents, security tooling. Read `docs/architecture-v2.md` before structural work and `progress.md` for the current state and next action.

## Layout
- `src-native/` gpui app · `crates/engine` engine (lib `engine`) · `crates/core` (`core-kit`) · `crates/kortex-*` · `crates/re` · `crates/visual` · `xtask/` · `mobile/` (Flutter, GPLv3).
- External open-source deps are pinned submodules in `third_party/`, built with `cargo xtask setup`.

## Rules
- Pure Rust. Non-Rust files only where listed in `scripts/rust-only-exceptions.txt`.
- Files ≤500 lines (aim ≤300); functions ≤100 lines. Allowlists only ever shrink.
- No unbounded buffers: use `core_kit` capped types.
- Agents talk ACP. No new MCP servers: port tools natively as a small in-process tool set.
- Security tools act only on in-scope, user-approved targets via `domain/security/scope`.
- No hardcoded user paths; resolve tools via `core_kit` tool paths.
- Never commit secrets, Apple firmware, or build output.

## Gates (run before every merge; report real output)
```sh
sh scripts/check-size.sh && sh scripts/check-rust-only.sh
sh scripts/check-fn-length.sh crates/engine && sh scripts/check-fn-length.sh src-native
(cd crates/engine && cargo test --lib && cargo test --test acp_server)
(cd src-native && cargo test) && sh scripts/soak.sh short
cargo audit --file <crate>/Cargo.lock   # 0 vulnerabilities
```

## Porting from the deleted React app
Reference: `git show cbccfbe0^1:src/<path>`. A green test suite is not parity: record the old behaviour on real inputs, compare step by step, fingerprint the first difference, add a regression test per fix.

## Pushing
Push only behind a clean scan, in one command: `gitleaks git --log-opts="github/main..HEAD" . && git push github <branch>:main`. Reviewed false positives go in `.gitleaksignore` with a reason.

## Workflow
- Work on `feat/…`, `fix/…`, `chore/…` branches; only `main` lives on GitHub.
- Update `progress.md` after each meaningful stage: what changed, checks run, open issues, next action.
