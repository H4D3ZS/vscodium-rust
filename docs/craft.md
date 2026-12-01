# Craft: rebuild a website as your own version

Study a public website, have a coding agent build your own version, compare, call it ready.
Uses [craft-anything](https://github.com/storytold/craft-anything) v0.6.1 (early alpha, MIT OR
Apache-2.0) in-process as a library. Its MCP server (~320 tools) is not used.

## Enable
`cargo build --features craft` in `src-native` (forwards to `crates/engine/craft`). Off by default:
without it the panel tab is hidden and the agent tools are not registered. Website study needs
Chromium (found by craft-anything's engine locator).

## Flow (`crates/engine/src/domain/craft/`)
- `Craft::study(target)`: photographs the page at 1440/768/390 px into `craft-out/<slug>/reference/`
  (no HTML kept, so the builder sees pictures and a layout/design blueprint only).
- `Craft::start_build(plan, agent)`: the agent writes `craft-out/<slug>/site/`, then the check runs and
  feeds measured differences back, up to `max_rounds` (default 3, stop at 90% alike).
- `Craft::check(result)` / `check_latest()`: serves the build on loopback, photographs it at the same
  widths, scores each width (craft-anything's perceptual similarity). `Craft::status()` feeds the panel.
- Builder: `AgentChoice::Builtin` (local Lemonade loop) or `AgentChoice::Acp(id)` from the ACP registry.
  craft-anything's own agent spawning is not used; the agent is rooted at the output folder and its
  permission prompts are the normal ACP prompts (panel: "The builder asks").

## Agent tools (built-in loop, 5, `craft/tools.rs`)
`craft_study{url}` `craft_build{agent?,goal?}` `craft_check` `craft_status` `craft_ready`.
`craft_study`, `craft_build`, `craft_check` are classified Dangerous (always prompt).

## Safety
- Clean-room mode is not an OS sandbox. Builds stay in `<workspace>/craft-out/<slug>/`.
- Only public http(s) targets (loopback/private/link-local hosts and embedded credentials refused).
- The panel requires ticking: you have the right to study and rebuild the target. Clean-room avoids
  copying code, but designs, branding, text and images can still be protected.

## Fork notes
`third_party/craft-anything` is upstream v0.6.1 plus one commit on `H4D3ZS/craft-anything` branch `vscodium/rsa-0.10`
(push the fork before others can clone). It bumps `crates/formats` and `crates/testkit` to rsa 0.10, p256/p384 0.14
(pulling crypto-bigint 0.7, ecdsa 0.17, signature 3) and sha2/sha1 0.11, rand 0.10, to clear RUSTSEC-2023-0071 (rsa
Marvin) and RUSTSEC-2026-0387 (crypto-bigint 0.5). Verify code is unchanged except rsa features (`pkcs1v15`, `encoding`);
tests move to `to_sec1_point` and `rand::rng()`. Upstream-PR ready; its formats/testkit/analysis/engines tests pass (2003).

## Limits
Websites only (apps and games need craft-anything's decompiler/engine crates). No real-site crawling
in tests: a fake probe and fake agent run against a tiny fixture site.

## Cost
Measured on macOS arm64, cold release build of the craft-anything library crates only: about 115 s wall (296 s CPU), 8 of its own crates plus ~190 new transitive crates (oxc, wasmparser, RustCrypto, image, png). rlibs total ~135 MiB (engine 84, formats 21, analysis 11). Final linked-binary delta was not measured; that is why the feature is off by default.
