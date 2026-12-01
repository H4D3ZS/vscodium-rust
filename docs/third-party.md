# Third-party dependencies

Every external open-source dependency is either a **pinned git submodule** under
`third_party/` or a **pinned release asset** (sha256-verified), and
`cargo xtask setup` builds/fetches it for the host OS. Nothing is committed as a
binary. Licenses were checked against the upstream `LICENSE` file or the
GitHub-reported SPDX id (2026-12-01); entries marked `?` were not verifiable
that way (GitHub reports no SPDX id) and are from upstream docs.

```
git clone --recursive <repo> && cd vscodium-rust
cargo xtask setup [--only go-ios,wda,hermes-skills,bug-bounty,bounty-skills,cyber-skills,ripgrep,rust-analyzer] [--target linux/arm64] [--force]
```

## Managed by `cargo xtask setup`

| Dep | Upstream | Pin | License | Size (shallow checkout) | Needs to build | Runtime |
|---|---|---|---|---|---|---|
| go-ios | https://github.com/danielpaulus/go-ios | submodule, tag `v1.3.2` | MIT | 20 MB | Go (`go.mod` wants a recent toolchain) | Optional: physical iOS devices (tunnel, mirror, pair, jailbreak ops). Output `tools/bin/ios[.exe]` |
| WebDriverAgent | https://github.com/appium/WebDriverAgent | submodule, tag `v16.15.3` | BSD-3-style (`LICENSE` + `PATENTS`) | 4 MB | macOS + Xcode + Apple Team ID (`WDA_TEAM_ID`) | Optional: touch/keyboard on physical iOS (`wda_client.rs` talks to it over HTTP :8100). Built and signed on a Mac only |
| hermes-agent | https://github.com/NousResearch/hermes-agent | submodule, tag `v0.23.5` (`update = none`) | MIT | 29 MB sparse (upstream repo is ~1.5 GB, so only `skills/` + `optional-skills/` are fetched, depth 1, blobless) | git | Runtime content: skills catalog read in place from `third_party/hermes-agent` (no copy) |
| claude-bug-bounty | https://github.com/shuvonsec/claude-bug-bounty (GitHub redirects it to awarexone/Agentic-Bug-Hunter, same history) | submodule, commit `94636a4` (`update = none`, fetched by xtask) | MIT | 9 MB shallow | Python >= 3.10 (WSL on Windows) | Optional, **off by default**, untrusted: its stdio MCP server runs from the isolated venv `tools/venvs/bug-bounty` (`cargo xtask setup --only bug-bounty`, pins in `xtask/data/bug-bounty-requirements.txt`: mcp 2.2.0, requests 2.34.2, wheels only) behind the scope guard. `install_tools.sh` is never run. See `docs/bug-hunting.md` |
| bounty-harness | https://github.com/zyphr-labs/bounty-harness (formerly Mr-Neutr0n/bounty-harness, which redirects) | submodule, commit `d594684` (`update = none`) | MIT | 0.5 MB sparse | git | Runtime content: only `.claude/skills/*/SKILL.md` is checked out (`--only bounty-skills`) and read in place, tagged `bug-bounty`. Its scripts, payloads and `references/` (incl. `shuvonsec-arsenal`, license unclear) are never fetched or run |
| secskills | https://github.com/trilwu/secskills | submodule, commit `ca53957` (`update = none`) | MIT (c) 2025 Tri Luu | 1.1 MB text (89 skills; 3 with illustrative `curl \| sh` skipped) | git | Skills pack, tags `audit` (core), `defense`, `offense`. Sparse `secskills-{core,defense,offense}/skills/**/*.md` |
| umbra-blue | https://github.com/umbrasec-labs/umbra-blue | submodule, commit `7cdda70` (`update = none`) | MIT (c) 2026 UMBRASEC (0xdev1) | 1.3 MB text (78 skills) | git | Skills pack, tag `defense`. Sparse `Skills/**/*.md`; `install.sh`, `tools/`, `*.json` never fetched |
| trailofbits-skills | https://github.com/trailofbits/skills | submodule, commit `149d7b2` (`update = none`) | **CC BY-SA 4.0** (Trail of Bits): attribution and ShareAlike for adaptations, see `NOTICE` | 2.0 MB text (62 skills in 26 security plugins) | git | Skills pack, tag `audit`. Only `plugins/<name>/skills/**/*.md`; hooks, `.mcp.json`, scripts, tests, evals never fetched |
| briiirussell-skills | https://github.com/briiirussell/cybersecurity-skills | submodule, commit `b198754` (`update = none`) | MIT (c) 2026 Bri Russell | 2.8 MB text (40 skills; `personal-opsec` and `security-comms` left out) | git | Skills pack, tags `offense` (7), `audit`, `threat-model`, `defense`. Sparse `skills/**/*.md`; `adapters/`, `agents/`, `scripts/`, `references/*.mjs`, `*.json` never fetched |
| unitone-skills | https://github.com/UnitOneAI/SecuritySkills | submodule, commit `70bc259` (`update = none`) | MIT (c) 2025 UnitOne.ai | 1.5 MB text (45 skills) | git | Skills pack, tags `defense`, `threat-model`. Sparse `skills/**/*.md`; `roles/`, `scripts/`, `tests/` never fetched |
| bug-hunting | https://github.com/m4vic/bug-hunting | submodule, commit `5c6946f` (`update = none`) | MIT (c) 2026 m4vic | 0.2 MB text (1 router skill + references) | git | Skills pack, tag `bounty`. Markdown only (no `banner.png`) |
| threat-modeling-skills | https://github.com/ivan-sincek/threat-modeling-agent-skills | submodule, commit `e6edc3d` (`update = none`) | MIT (c) 2026 Ivan Sincek | 0.04 MB text (3 skills: STRIDE, DREAD, PASTA) | git | Skills pack, tag `threat-model`. Sparse `markdown/**/*.md` (the `json/` copies are not fetched) |
| claude-red | https://github.com/SnailSploit/claude-red | submodule, commit `6196ba7` (`update = none`) | MIT (c) 2024-2025 SnailSploit / Kai Aizen | 3.3 MB text (58 of 79 skills) | git | Skills pack, tag `offense`, scope-gated. The 7 malware-development skills (keylogger, EDR evasion, shellcode, anti-forensics, C2, exfiltration, initial access) and the 14 wireless skills are never fetched |
| mukul975-skills | https://github.com/mukul975/Anthropic-Cybersecurity-Skills | submodule, commit `54a7988` (`update = none`) | **Apache-2.0**, see `NOTICE`. **Not affiliated with, endorsed by or sponsored by Anthropic** despite the repository name | 4.0 MB text (286 of 818 skills) | git | Skills pack, tag `defense`. Only an allowlist of non-duplicate defensive skills (`xtask/src/pack_data.rs`): `SKILL.md` + `references/*.md`. `scripts/`, `assets/` and files with `curl \| sh` never fetched |
| ripgrep | https://github.com/BurntSushi/ripgrep | release `16.0.0`, sha256 pinned in `xtask/src/main.rs` | Unlicense OR MIT | 6 MB download | none (release asset; curl + tar) | Runtime: agent grep; lands in `crates/engine/bundles/ripgrep/` |
| rust-analyzer | https://github.com/rust-lang/rust-analyzer | `rustup component add rust-analyzer` | MIT OR Apache-2.0 | n/a | rustup | Optional: Rust IntelliSense |

## Cybersecurity skill packs (`--only cyber-skills`)

Nine text-only packs, 662 skills in total, tagged `offense` (102), `defense` (449), `audit` (105),
`bounty` (1) and `threat-model` (5). The pins and selections come from the 2026-12-01 vetting report.
Upstream content is untrusted:

- **Fetch.** One pinned commit, depth 1, blobless, non-cone sparse set of `*.md` globs plus negated
  excludes (`update = none`, like hermes). After checkout `xtask` verifies the tree holds only
  Markdown plus `LICENSE`, no `scripts`/`hooks`/`tools`/`assets` component, and none of the declared
  excludes. Total on disk: about 16 MB of text (26 MB with the shallow `.git` objects).
- **Vetting scan.** Every setup re-scans the fetched text for override phrases ("ignore previous
  instructions"), zero-width/bidi/tag characters, `curl | sh`, long base64 blobs and webhook/OAST
  hosts. A hit fails setup unless its `pack|path|rule` is in `xtask/data/skill-scan-allow.txt`. The
  entries there were read in context: detection rules, injection-test payloads, official rustup lines.
  Bumping a pin re-runs the scan, so new hits need a fresh review.
- **Lock.** `third_party/skills.lock` records the commit and a content hash of each whole checkout
  (roots `["."]`, so the licence text is covered). The engine refuses a pack that is edited, has an
  extra file or has no lock entry, at scan time and again at load.
- **Loader.** A pack's `allowed-tools`, `hooks`, `context` and `model` frontmatter is ignored: only
  `name` and `description` count, and a pack skill never narrows or widens tools. `offense` and
  `bounty` skills (plus `dast-config`, `scanner-tuning`, `firebase-apk-scanner`) get the scope rule
  prepended: they apply only to in-scope, approved targets (`domain/security/scope`).
- **Catalog.** The prompt shows `Security skill tags: offense 102, defense 449, ...` and the
  `search_skills {query, tag?, limit?}` tool returns the top matches (default 8, max 25). About 120
  tokens instead of about 29,600 for listing every skill.
- **Licences.** MIT texts stay in each pack's `LICENSE`. Trail of Bits is CC BY-SA 4.0 and
  mukul975 is Apache-2.0, both with entries in `NOTICE`.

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

## Native JSON / YAML language servers (`crates/schema-engine`, `ls-json`, `ls-yaml`)

Pure Rust, no Node. `vscodium-json-ls` and `vscodium-yaml-ls` are the default servers for
`json`/`jsonc`/`yaml` (`lsp_native.rs`); build and stage them with `cargo xtask build-ls`
(output `crates/engine/binaries/lsp/`). Licenses checked against the upstream `LICENSE` files
and `cargo info` (2026-12-02).

| Dep | Upstream | License | Role |
|---|---|---|---|
| vscode-json-languageservice | https://github.com/microsoft/vscode-json-languageservice | MIT, (c) Microsoft | **Behaviour reference, credited.** Diagnostic wording, completion/hover rules (`defaultSnippets`, `enumDescriptions`, `markdownDescription`, best-match reporting for `anyOf`/`oneOf`) and the "validate once, collect matching schemas per node" design were ported as ideas. No code copied; the repo was not run. |
| yaml-language-server | https://github.com/redhat-developer/yaml-language-server | MIT, (c) 2017 Red Hat Inc. and others | **Behaviour reference, credited.** Modeline `# yaml-language-server: $schema=`, `yaml.schemas` settings shape, multi-document handling and completion on half-typed lines. No code copied; the repo was not run. |
| JSON-Schema-Test-Suite | https://github.com/json-schema-org/JSON-Schema-Test-Suite (tag Test-JSON-Schema-Acceptance-1.041) | MIT, (c) 2012 Julian Berman | Test fixtures only: `tests/draft{4,6,7,2019-09,2020-12}/*.json` (no `optional/`) and `remotes/` (no draft3/v1) vendored under `crates/schema-engine/tests/fixtures/jsts/` with its `LICENSE`. |
| SchemaStore | https://github.com/SchemaStore/schemastore | Apache-2.0 | `crates/schema-engine/data/schemastore-catalog.json`: snapshot of `catalog.json` trimmed to name, url, fileMatch (1448 entries, 2026-12-02). Test fixtures `package.json`, `tsconfig.json`, `github-workflow.json` schemas under `tests/fixtures/schemas/`. Schema text is fetched at run time (SSRF-guarded, cached, `schemaStore.enable` to turn off). |
| compose-spec | https://github.com/compose-spec/compose-go (`schema/compose-spec.json`) | Apache-2.0 | Test fixture schema only. |
| JSON Schema metaschemas | https://json-schema.org (draft-04/06/07, 2019-09, 2020-12) | BSD-3-Clause / AFL-3.0 (spec text terms) | Bundled in `schema-engine/data/metaschema/` so `$schema` / `$ref` to a metaschema never needs the network. |
| saphyr-parser | https://crates.io/crates/saphyr-parser (0.4) | MIT OR Apache-2.0 | YAML events with spans. |
| lsp-server, lsp-types | https://crates.io/crates/lsp-server (0.10), https://crates.io/crates/lsp-types (0.97) | MIT OR Apache-2.0, MIT | LSP transport and types. |
| fancy-regex, url, ureq, sha2, serde_json, crossbeam-channel | crates.io | MIT / Apache-2.0 | `pattern` with look-around, URI resolution, rustls HTTPS fetch, cache file names, JSON values, event loop. |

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

## AI app hunting pack (`crates/engine/bundles/owasp-ai-skills/`)

| Dep | Upstream | License | Role |
|---|---|---|---|
| OWASP GenAI Security Project: LLM Top 10, Agentic Applications Top 10 | https://genai.owasp.org | CC BY-SA 4.0 | Rewritten into `owasp-*` SKILL.md checklists; the pack is CC BY-SA 4.0 (see its `NOTICE.md`). ASI names unverified against the PDF. |
| OWASP Agentic Skills Top 10 | https://owasp.org/projects/agentic-skills-top-10 | CC BY-SA 4.0 (repo `LICENSE.md`) | Same pack. Markdown only, never executed. |
