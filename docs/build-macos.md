# Building VSCodium-Rust on macOS (Apple Silicon)

The IDE is a native gpui app (`src-native/`) over the `crates/engine` library.
Only a Rust toolchain and Xcode are needed — no Node, no WebView.

## Prereqs (one time)
```bash
xcode-select --install                                  # Apple Command Line Tools
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh   # Rust
rustc --version
```
Apple Silicon builds native **aarch64-apple-darwin** by default. gpui needs a full
Xcode (Metal toolchain), not just the Command Line Tools.

## Dev run
```bash
cd src-native
cargo run
```

## Release bundle (.app + .dmg)
```bash
make package-macos          # == VERSION=... bash scripts/build-macos-dmg.sh
# output: dist/*.dmg
```

## Mac specifics
- **Terminal:** `default_consumer_shell()` is `cfg(windows)`-gated for Git Bash; on macOS it uses `$SHELL`.
- **iOS Simulator mirror:** needs full Xcode; `scripts/mac-dev-verify.sh` checks `simctl` and compiles the sim-capture/sim-input helpers.
- **Local AI on Apple Silicon:** Lemonade is AMD/x86-oriented — point the model picker at a hosted model with your own API key, or run `llama.cpp` (Metal) and set it as an OpenAI-compatible endpoint.
- **Code signing / Gatekeeper:** if Gatekeeper blocks the `.app`, right-click → Open, or `xattr -dr com.apple.quarantine <App>.app`. Distribution needs a Developer ID cert + notarization.
- **tree-sitter-typescript** is pinned to `=0.23.0` for a Windows/MSVC reason — it compiles fine on Mac; leave the pin.

## If the build fails
- Missing system lib → the first error names it; install via `brew`.
- Run `scripts/mac-dev-verify.sh` for an environment check.
