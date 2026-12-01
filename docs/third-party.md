# Third-party dependencies

Every external open-source dependency is either a **pinned git submodule** under
`third_party/` or a **pinned release asset** (sha256-verified), and
`cargo xtask setup` builds/fetches it for the host OS. Nothing is committed as a
binary. Licenses were checked against the upstream `LICENSE` file or the
GitHub-reported SPDX id (2026-12-01); entries marked `?` were not verifiable
that way (GitHub reports no SPDX id) and are from upstream docs.

```
git clone --recursive <repo> && cd vscodium-rust
cargo xtask setup [--only go-ios,wda,hermes-skills,bug-bounty,bounty-skills,ripgrep,rust-analyzer] [--target linux/arm64] [--force]
```

## Managed by `cargo xtask setup`

| Dep | Upstream | Pin | License | Size (shallow checkout) | Needs to build | Runtime |
|---|---|---|---|---|---|---|
| go-ios | https://github.com/danielpaulus/go-ios | submodule, tag `v1.3.2` | MIT | 20 MB | Go (`go.mod` wants a recent toolchain) | Optional: physical iOS devices (tunnel, mirror, pair, jailbreak ops). Output `tools/bin/ios[.exe]` |
| WebDriverAgent | https://github.com/appium/WebDriverAgent | submodule, tag `v16.15.3` | BSD-3-style (`LICENSE` + `PATENTS`) | 4 MB | macOS + Xcode + Apple Team ID (`WDA_TEAM_ID`) | Optional: touch/keyboard on physical iOS (`wda_client.rs` talks to it over HTTP :8100). Built and signed on a Mac only |
| hermes-agent | https://github.com/NousResearch/hermes-agent | submodule, tag `v0.23.5` (`update = none`) | MIT | 29 MB sparse (upstream repo is ~1.5 GB, so only `skills/` + `optional-skills/` are fetched, depth 1, blobless) | git | Runtime content: skills catalog read in place from `third_party/hermes-agent` (no copy) |
| claude-bug-bounty | https://github.com/shuvonsec/claude-bug-bounty (GitHub redirects it to awarexone/Agentic-Bug-Hunter, same history) | submodule, commit `94636a4` (`update = none`, fetched by xtask) | MIT | 9 MB shallow | Python >= 3.10 (WSL on Windows) | Optional, **off by default**, untrusted: its stdio MCP server runs from the isolated venv `tools/venvs/bug-bounty` (`cargo xtask setup --only bug-bounty`, pins in `xtask/data/bug-bounty-requirements.txt`: mcp 2.2.0, requests 2.34.2, wheels only) behind the scope guard. `install_tools.sh` is never run. See `docs/bug-hunting.md` |
| bounty-harness | https://github.com/zyphr-labs/bounty-harness (formerly Mr-Neutr0n/bounty-harness, which redirects) | submodule, commit `d594684` (`update = none`) | MIT | 0.5 MB sparse | git | Runtime content: only `.claude/skills/*/SKILL.md` is checked out (`--only bounty-skills`) and read in place, tagged `bug-bounty`. Its scripts, payloads and `references/` (incl. `shuvonsec-arsenal`, license unclear) are never fetched or run |
| ripgrep | https://github.com/BurntSushi/ripgrep | release `16.0.0`, sha256 pinned in `xtask/src/main.rs` | Unlicense OR MIT | 6 MB download | none (release asset; curl + tar) | Runtime: agent grep; lands in `crates/engine/bundles/ripgrep/` |
| rust-analyzer | https://github.com/rust-lang/rust-analyzer | `rustup component add rust-analyzer` | MIT OR Apache-2.0 | n/a | rustup | Optional: Rust IntelliSense |

## Submodules not built by xtask

| Dep | Upstream | Pin | License | Size | Role |
|---|---|---|---|---|---|
| ios-builder | https://github.com/MobAI-App/ios-builder | commit `780aa3f` (the old gitlink) | MIT | 15 MB | Reference only: the Rust mobile build flow reimplements its ideas, no code used at runtime |
| omarchy-iphone-mirror | https://github.com/daniellemky/omarchy-iphone-mirror | commit `cd076dc` (the old gitlink) | MIT | 0.4 MB | Reference only (credited in `mobile_bridge.rs`, MCP store text) |
| craft-anything | https://github.com/storytold/craft-anything | submodule, tag `v0.6.1` (`48a9c5a`), shallow | MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`; ArtCraft name and logos are excluded, not used here) | 23 MB | Library only, behind the off-by-default `craft` cargo feature of `crates/engine`: path deps on its `engine`, `platform`, `evidence` crates (plus their workspace deps). Its egui app, CLI, MCP server, `ai` and `ui-egui` crates are never built. Needs Chromium at runtime for website study. See `docs/craft.md`. Cargo needs the checkout present to resolve the optional path deps, even with the feature off |
| Cairn | none found | removed | n/a | n/a | Stale gitlink with no `.gitmodules` entry and no discoverable public upstream. `apex.rs` still spawns a "Cairn" server from a local workspace folder, so that stays a user-provided tool |

## Resolved from the host (not built or fetched here)

`tool_paths.rs` order: env override, then `<exe or repo>/tools/bin`, then `PATH`.

| Tool | Upstream | License | Needed for | Required? |
|---|---|---|---|---|
| git | https://github.com/git/git | GPL-2.0 | workspace, agent git tools | Required |
| Node, npm/npx | https://github.com/nodejs/node | MIT | JS frameworks, typescript-language-server | Optional |
| typescript-language-server | https://github.com/typescript-language-server/typescript-language-server | Apache-2.0 | TS/JS LSP | Optional (PATH) |
| kotlin-language-server | https://github.com/fwcd/kotlin-language-server | MIT | Kotlin LSP | Optional (PATH) |
| clangd | https://github.com/clangd/clangd (LLVM) | Apache-2.0 WITH LLVM-exception | C/C++ LSP | Optional (PATH) |
| gopls | https://github.com/golang/tools | BSD-3-Clause | Go LSP | Optional (PATH) |
| pyright | https://github.com/microsoft/pyright | MIT ? | Python LSP | Optional (PATH) |
| sourcekit-lsp | https://github.com/swiftlang/sourcekit-lsp | Apache-2.0 | Swift LSP | Optional (ships with Xcode) |
| frida | https://github.com/frida/frida | wxWindows Library Licence 3.1 ? | live hooks in jailbreak ops | Optional (`FRIDA_PATH`, `pip install frida-tools`) |
| zsign | https://github.com/zhlynn/zsign | MIT | sign `.ipa` with real certs | Optional (`ZSIGN_PATH`) |
| ldid | https://github.com/ProcursusTeam/ldid | AGPL-3.0 | ad-hoc signing | Optional (`LDID_PATH`) |
| ideviceinstaller, idevice_id | https://github.com/libimobiledevice/ideviceinstaller | GPL-2.0 (idevice_id: libimobiledevice, LGPL-2.1) | install to device | Optional |
| CyberStrike | https://github.com/CyberStrikeus/CyberStrike (opencode fork) | user-installed (`npm i -g @cyberstrike-io/cyberstrike`); not bundled, vendored or submoduled | AGPL-3.0-only | n/a | Optional ACP agent (`cyberstrike acp`), off until opted in. Runs outside our MCP scope guard |
| Xcode (`xcrun`, `xcodebuild`, `swiftc`, `simctl`) | Apple | proprietary | iOS simulator, WDA build | Optional, macOS only |
| Android SDK (`adb`, `emulator`) | https://source.android.com | Apache-2.0 | Android devices | Optional |
| Flutter / Dart | https://github.com/flutter/flutter | BSD-3-Clause | Flutter framework support | Optional |
| mpv | https://github.com/mpv-player/mpv | GPL-2.0+ / LGPL-2.1+ ? | iPhone mirror player | Optional |
| llama.cpp (`llama-server`) | https://github.com/ggml-org/llama.cpp | MIT | local AI | Optional |
| semgrep | https://github.com/semgrep/semgrep | LGPL-2.1 | security scans | Optional |
| radare2 (`r2`) | https://github.com/radareorg/radare2 | LGPL-3.0 ? | binary analysis | Optional |
| tgrep | in-repo (`tgrep/`, `cargo xtask tgrep`) | repo license | trigram search | Optional |
| Ghidra (`analyzeHeadless`) | https://github.com/NationalSecurityAgency/ghidra | Apache-2.0 | `re_decompile` / RE panel decompiler (default fallback); ephemeral read-only project per call, script generated at run time | Optional (`ANALYZEHEADLESS_PATH`, `GHIDRA_INSTALL_DIR`, or PATH). Never bundled |
| IDA Pro 9 (idalib) | https://hex-rays.com/ida-pro | proprietary (user's licence) | Preferred decompiler backend when built with `--features ida` | Optional (`IDADIR`). Never bundled; see "Reverse engineering" below |

## Reverse engineering (`crates/re`)

Pure Rust and read-only: a target is parsed, never executed. Nothing below is
bundled or fetched at build time unless noted.

| Dep | Upstream | License | Role |
|---|---|---|---|
| REA (Reverse Engineer Anything) | https://github.com/morluto/rea, reference commit `93cc3d3` | MIT, (c) 2026 morluto | **Design and methodology reference, credited.** Its evidence model (observation vs inference vs unknown, source provenance, explicit limitations, never executing the target) shaped `re::model`; its investigation guidance was rewritten into the `re-*` SKILL.md pack in `crates/engine/bundles/re-skills/` (licence text in its `NOTICE.md`). No REA code, MCP server or Node runtime is used; the repo was read as untrusted data and never run. |
| ida-pro-mcp | https://github.com/mrexodia/ida-pro-mcp, reference commit `13e480c` | MIT, (c) 2025 Duncan Ogilvie | **Design reference only**: its tool list guided which operations the curated `re_*` tools expose (decompile, disassemble, xrefs, rename/comment, function lookup). No code used; no MCP. |
| goblin | https://crates.io/crates/goblin (0.10) | MIT | PE / ELF / Mach-O parsing |
| zip | https://crates.io/crates/zip (9) | MIT | APK container, read in memory with path/symlink/size/ratio guards |
| idalib | https://crates.io/crates/idalib (0.11.1+9.5.261026; repo https://github.com/idalib-rs/idalib) | MIT OR Apache-2.0 | Optional feature `ida` (off by default): in-process IDA 9 headless library for the IDA decompiler backend |

The .NET metadata reader (ECMA-335), AXML decoder, DEX class reader, ASAR
reader and signature scanner are written in-tree.

### Enabling the IDA backend

IDA is the user's own licensed install; it is never bundled. The default build
needs none of it. To enable:

1. Install IDA Pro 9.5 with Hex-Rays and the matching IDA SDK, plus LLVM/Clang
   (bindgen). `idalib` 0.11.x targets IDA 9.5 (0.10.x: 9.4, 0.9.x: 9.3sp1, 0.7.x:
   9.2; pick the matching `idalib` in `crates/re/Cargo.toml`).
2. `export IDADIR=<dir containing the ida executable>` (and the SDK location as
   idalib's README describes).
3. `CARGO_SHARED_DEPS=0 cargo build --features ida` in `src-native/` (or
   `cargo test --features ida` in `crates/re`).

Backend selection for `re_decompile` and the RE panel: IDA (feature on and an
install found), then Ghidra, else the message "no decompiler installed".
`idalib` 0.11 has no rename API, so `re_annotate` renames fail with a clear
message; comments work. The `ida` module has not been linked in CI (no SDK).

## Environment overrides

`GO_IOS_PATH`, `FRIDA_PATH`, `ZSIGN_PATH`, `LDID_PATH`, `ANALYZEHEADLESS_PATH`, `GHIDRA_INSTALL_DIR`, `IDADIR`, `WDA_PATH` (a signed
`WebDriverAgentRunner-Runner.app` or `.ipa`), `WDA_TEAM_ID` / `WDA_BUNDLE_ID`
(xtask WDA build). Any other tool: `<NAME>_PATH`.

## What cannot be built from source everywhere

- **WDA** needs macOS + Xcode + an Apple developer team. On Windows/Linux, build
  once on a Mac and set `WDA_PATH` (or copy it into `tools/bin/`).
- **go-ios** needs a Go toolchain on the building machine; cross-build with
  `--target <os/arch>` (output in `tools/bin/<os>-<arch>/`).
- LSP servers other than rust-analyzer are intentionally not built or bundled;
  install them on `PATH`.
