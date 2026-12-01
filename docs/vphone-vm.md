# vphone VM: a real iOS guest on macOS (build it yourself)

vscodium-rust can drive a **real iOS guest** — a full iOS kernel booted in Apple's
Virtualization.framework — from its **vPhone (VM)** panel: live screen, touch,
hardware keys, app install, from the same machine or another one on your LAN.

Everything on our side is open source in this repo. The VM engine is
[Lakr233/vphone-cli](https://github.com/Lakr233/vphone-cli) (MIT). **We ship no
binaries, VM images, or Apple firmware** — you build and provision your own.

| Piece | Where | What it does |
|---|---|---|
| VM engine | [vphone-cli](https://github.com/Lakr233/vphone-cli) (upstream) | Boots the iOS guest, exposes the `vphoned` HTTP API |
| Engine integration | `crates/engine/src/domain/mobile/vphone_cli.rs` | Finds the bundle, launches VMs, pairing, frame + input RPCs |
| Device panel | `src-native/src/panels/vphone.rs` | Screen, touch, keys, LAN sharing, pairing codes |
| Fast capture | `tools/vphone-hostcap/` | Host-side ScreenCaptureKit proxy: ~35 fps vs the guest's ~6–8 |
| Remote driving | `docs/vphone-lan-demo.md` | Drive a Mac's guest from another machine |

## Requirements and caveats

- Apple Silicon Mac, a recent macOS — see upstream's Quick Start for exact versions.
- **SIP and AMFI must be disabled** for the private virtualization entitlements.
  This lowers your Mac's security: use a dedicated research machine, not your daily driver.
- **Apple firmware (IPSW) is not redistributable.** vphone-cli fetches/uses it on
  your machine; never commit or share IPSWs, VM disks, or `VPhone.bundle` builds.
- Fast internal storage: first boot does many small writes and is very slow on USB disks.

## 1. Build and provision vphone-cli (upstream)

Follow the upstream **[Quick Start](https://lakr233.github.io/vphone-cli/get-started/quick-start)**:
host settings, install Launchpad + `VPhone.bundle`, create your first VM.
The IDE finds the engine at `~/.vphone/…/VPhone.bundle` or `~/.vphone/bin/vphone-cli`;
set `VPHONE_CLI=/path/to/vphone-cli` if you put it elsewhere.

## 2. Run it from the IDE

1. Build and start the IDE (`src-native`, see README).
2. Open **DEVICES → vPhone (VM)**, pick your VM, **Launch**. It runs headless by
   default — frames come from the guest API, so the VM window is unnecessary.
3. Interact in the panel: tap, swipe, hardware keys, install apps.

## 3. Optional: fast frames with vphone-hostcap

```sh
cargo build --release --manifest-path tools/vphone-hostcap/Cargo.toml
vphone-hostcap <vm-name> <guest-url> <token> <listen-port>   # run in the GUI session
```

Point the IDE's pairing at the helper's port. Details and the Screen Recording
permission it needs: `tools/vphone-hostcap/README.md`.

## 4. Optional: drive it from another machine

Turn **LAN: on** before launching, then **Copy pairing** and paste the code into
the IDE on the other machine. Full walkthrough: `docs/vphone-lan-demo.md`.

## Troubleshooting

- **"not enough free space"** — the firmware install step refuses below its free-space floor; free disk first.
- **~6–8 fps** — that's the guest's own JPEG encoder; use vphone-hostcap.
- **Pairing code stopped working** — codes carry the guest's current token; re-copy after a relaunch.
