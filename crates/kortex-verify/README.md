# kortex-verify

MIT. Checks a proposed code patch with the compiler before it touches the real
workspace.

## What it does

- `shadow`: `ShadowVFS` copies a workspace (skipping `target`, `.git`, `.aim`,
  `.hades_cache`; only `src` and top-level files, depth-limited) into a temp
  dir and applies a patch there. `SymbolicVerifier` runs
  `cargo check --message-format=json` in it. `ReasoningLoop` is the two
  combined.
- `diagnostic`: `Diagnostic` / `Span` parsed from cargo JSON (primary span
  preferred), and `score()`: 1.0 for no diagnostics, 0.0 if any is an error,
  otherwise `1 - 0.1 * n` floored at 0.1.
- `verify`: `CorrectionLoop` applies a `CodePatch` to the shadow copy,
  compiles it, and on failure sends the diagnostics to a `PatchSource` for a
  corrected patch, up to `LoopConfig::max_attempts`. Only a patch that
  compiles can be committed to the real tree (`commit_on_success`).
- `lemonade`: `LemonadeAgent`, a `PatchSource` that calls a local
  OpenAI-compatible chat endpoint (blocking `reqwest`). `parse_patch` rejects
  absolute paths and paths escaping the workspace.

## Limits

`Outcome::Compiles` means the workspace type-checks. It does not mean the
change is correct. Rust projects only (it shells out to `cargo`).

## Test

    CARGO_SHARED_DEPS=0 cargo test
