# VSCodium-Rust

A local-first, agentic IDE with a **native, GPU-accelerated UI written in pure
Rust** on [gpui](https://www.gpui.rs/). The editor is VS Code–shaped; the agent
loop, indexing, process management, and rendering all run in one native process
— no Electron, no WebView, no JS main thread. Local models run on AMD hardware
through **[Lemonade](https://github.com/lemonade-sdk/lemonade)** and **ROCm** —
llama.cpp directly, no Ollama wrapper in the path.

![VSCodium-Rust](pics/1.png)

> **Human-authored, AI-assisted.** Architecture, technical approach, and every
> merge decision are human. AI generates code under that direction; every
> generated line is reviewed and tested against real hardware before it lands,
> feature by feature.

> **Product note:** the shipping IDE is the native gpui shell in **`src-native/`**
> (binary `vscodium-rust`). It consumes the Rust engine in `src-tauri/` as a
> library (`--no-default-features`) — the `domain/` layer without Tauri or a
> WebView. The older Tauri v2 + React shell (`src/`, `src-tauri/.../commands/`)
> is on a maintenance path; new work targets `src-native`.

## What's open, what's not

- **This repository — MIT.** The editor, the agent loop, indexing, the local
  inference client, the mobile toolchain: everything you can build and run
  yourself. See [LICENSE](LICENSE).
- **`kortex/` (submodule)** — a separate repo, **AGPL-3.0**. Pulled in at
  `git submodule update --init`, not covered by this repo's MIT license.
- **Cloud AI routing, hosted Neural VFS compression, subscription
  management** — hosted services on Cyber-Ifrit infrastructure, not source in
  this repo. See [COMMERCIAL-LICENSE.md](COMMERCIAL-LICENSE.md).

## What you get

- **Native, responsive UI** — rendered on the GPU via gpui (Vulkan on
  AMD/Linux/Windows). Git, search, and LSP (hover, go-to-definition, format,
  find-references, completions) all run off the UI thread, so the window never
  blocks on a slow git remote or language server.
- **Local inference via [Lemonade](https://github.com/lemonade-sdk/lemonade)** —
  an OpenAI-compatible server (`:13305`) running real llama.cpp, tuned for local
  hardware (AMD included). Optional **two-model split**: a big reasoner on the
  bundled ROCmFPX server, and a small fast **Operator** (`qwen3.5:4b` by default)
  for sub-agents and the APEX specialist bank. See
  [`docs/kortex-lemonade-architecture.md`](docs/kortex-lemonade-architecture.md).
  Prompts can route through **kortex** (AGPL-3.0 submodule):
  - **KV-slot cache** (`:1537`) — skips re-prefilling repeated prompt prefixes.
  - **AIM retrieval proxy** (`:1536`) — embeds the request, searches a dense
    `.aim` catalog of the workspace, and prepends only the chunks that clear the
    gate — *less, more relevant* context instead of the whole repo.
  - **VFS daemon** (`:1538`) — manages `.aim` memory and file watching.
  - **Speculative decoding** — prompt-lookup n-grams and/or the model's MTP head,
    verified by the full model so output is unchanged. See
    [`docs/kortex-decode-throughput.md`](docs/kortex-decode-throughput.md).
- **Agentic by default** — multi-turn tool loop with verify-before-done, a shadow
  workspace for safe edits, background agents for long work.
- **Local-first** — code and model traffic stay on your machine unless you point
  a provider at a remote endpoint.
- **Editor** — native gpui text editor, FIM tab-autocomplete, inline agent-edit
  diff with per-hunk accept/reject, Git status/diff/commit/graph, integrated
  terminal (PTY), test explorer, and a command palette.
- **Code intelligence** — vector semantic search, symbol + chunk index, LSP
  diagnostics, distilled knowledge briefs.
- **Security & ML** — APEX specialist routing, headless-browser automation,
  secret scanning, mobile static audit (MobHunt), PyTorch train loop + ONNX
  export. These are for **authorized** targets only — see [SECURITY.md](SECURITY.md).

## Cross-platform mobile development

A pure-Rust mobile toolchain lives in `src-tauri/src/domain/mobile/` (Tauri-
independent, so the gpui IDE calls it directly). The focus is cross-platform
mobile dev — **priority Flutter and React Native**, with Kotlin Multiplatform,
Xamarin/.NET MAUI, and Cordova supported:

- **Framework detection** — identifies Flutter (`pubspec.yaml`), React Native /
  Expo (`package.json`), Kotlin Multiplatform (Gradle), Xamarin/MAUI (`.csproj`),
  and Cordova (`config.xml`) from a workspace.
- **Build / run / hot-reload** — a per-framework command model (`flutter`, `npx
  react-native`, `npx expo`, Gradle, `dotnet`, `cordova`) driven by a streaming
  process runner that resolves the Windows `.cmd`/`.bat` shims and manages the
  Metro/Expo bundler lifecycle.
- **iOS from Windows/Linux, no Mac** — local ARM64 Mach-O compile, `.ipa`
  packaging, `zsign`/`ldid` signing, `go-ios` install; a pure-Rust **App Store
  Connect** client (ES256 JWT) for TestFlight/App Store; cloud Xcode builds via
  GitHub Actions are in progress. See [`docs/mobile.md`](docs/mobile.md).
- **Devices & mirroring** — physical iPhone control + a pure-Rust CoreDevice
  HEVC screen mirror; an iPhone emulator is an in-progress Rust component.

## Quick start

**Prerequisites:** Rust (rustup) · a Vulkan-capable GPU ·
[Lemonade](https://github.com/lemonade-sdk/lemonade) (optional, for local AI)

```bash
git clone https://github.com/H4D3ZS/vscodium-rust.git
cd vscodium-rust
git submodule update --init --recursive    # kortex, turbovec

# Optional local AI backend:
lemonade pull Huihui-gemma-4-12B-agentic-abliterated-i1-Q4_K_M
lemonade serve                              # :13305

# Build and run the native IDE:
cd src-native
cargo run                                   # debug
cargo build --release                       # optimized (thin LTO)
```

Avoid 2-bit quants — measured 0/6 on tool calling and 2.5–4× slower.
macOS: [`docs/build-macos.md`](docs/build-macos.md) · Release: [`docs/release.md`](docs/release.md).

## Testing & quality gate

Both Rust crates are kept **warning-clean** (clippy) and green.

```bash
# the native IDE
cd src-native
cargo fmt --all
cargo clippy --lib -p vscodium-rust    # must be clean
cargo test --lib                        # 161 tests

# the engine/domain lib, in the config the IDE consumes
cd ../src-tauri
cargo clippy --lib --no-default-features
cargo test --lib --no-default-features
```

The UI thread must never block on I/O — git/process/network/filesystem/LSP work
runs on a background thread (see the patterns in [CONTRIBUTING.md](CONTRIBUTING.md)).

## Architecture

Clean/DDD layering: `domain → application → infrastructure`. The `domain/` engine
is shell-agnostic and compiles into both the gpui and (legacy) Tauri shells; only
the `#[tauri::command]` layer is Tauri-specific. Full map and conventions:
[`ARCHITECTURE.md`](ARCHITECTURE.md).

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) — build/verify gate, the responsiveness
rules, and the clippy-clean standard. Participation is governed by
[CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md). Report vulnerabilities via
[SECURITY.md](SECURITY.md), not public issues.

## License

MIT — see [LICENSE](LICENSE). The `kortex` submodule is AGPL-3.0 (separate repo).
Hosted cloud services are proprietary — see
[COMMERCIAL-LICENSE.md](COMMERCIAL-LICENSE.md).

Built on [gpui](https://www.gpui.rs/), [VSCodium](https://vscodium.com/),
[Lemonade](https://github.com/lemonade-sdk/lemonade),
[go-ios](https://github.com/danielpaulus/go-ios),
[ldid](https://github.com/ProcursusTeam/ldid). The cross-platform mobile build
flow is an independent Rust reimplementation of the ideas in the MIT-licensed
[ios-builder](https://github.com/MobAI-App/ios-builder) (no code vendored).

iPhone emulation on Apple Silicon builds on two MIT projects — credit to their
authors: [vphone-cli](https://github.com/Lakr233/vphone-cli) by
[Lakr233](https://github.com/Lakr233), and
[darwin-vm](https://github.com/jprx/darwin-vm) by [jprx](https://github.com/jprx).
