# Mobile toolchain (Android + iPhone)

Everything is driven from the **Devices** panel (right sidebar → DEVICES).

## Android

Launch a headless AVD; the panel embeds the display via `start_emulator_stream` +
`emulator:frame` events (using the SDK-resolved `adb.exe`, not bare `adb` on PATH).
Tap the canvas to send `input tap`. First-time SDK setup: install the Android command-line tools (Android Studio or `sdkmanager`) and set `ANDROID_HOME`.

## iPhone

### macOS, with full Xcode installed

The **iPhone** tab can drive a headless **Xcode Simulator mirror** (no
`Simulator.app` window) — `crates/engine/src/domain/mobile/ios_simulator.rs`.
Requires:

- Full **Xcode** (not just Command Line Tools) — `sudo xcode-select -s /Applications/Xcode.app`
- At least one iOS simulator runtime downloaded

Open **Devices → iPhone → ▶ Mirror**. Helper binaries compile once into
`~/Library/Caches/com.hades.vscode-rust-app/ios-simulator/`; sources are in
`tools/ios-simulator/helpers/` (MIT, from
[codex-plusplus-ios-simulator](https://github.com/b-nnett/codex-plusplus-ios-simulator)).

### Windows / Linux

No hardware-virtualised iOS option exists on non-Apple hosts today. The Rust
emulator above is the planned path; for now, Windows/Linux users build and
**deploy to a physical iPhone** — see [Sideloading](#sideloading) and the iOS
build pipeline in the [README](../README.md#what-you-get).

## Sideloading to a physical device

- **[go-ios](https://github.com/danielpaulus/go-ios)** — install and launch `.ipa`
  builds from any OS, no Xcode.
- **[AltStore](https://github.com/altstoreio/AltStore)** — not bundled (AGPL);
  install AltServer separately for 7-day-cert sideload.

`iPhoneOS.sdk` is the one asset we can't redistribute — supply your own via
`SDKROOT` or the in-app **Import SDK**.
