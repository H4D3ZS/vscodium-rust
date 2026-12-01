# Device panels: `panels/apex/` and `panels/mobile/`

Each folder is one panel; every file is a concern. Public paths are unchanged
(`panels::apex::*` and `panels::mobile::*` are re-exported from each `mod.rs`).
Shared state is the `ApexState` singleton (`apex/models.rs`, `get_apex_state()`);
helpers `with_state(|a| ..)` and `log(..)` lock it and push to the capped console.

## apex/ (security + physical iPhone)

| Concern | Files |
|---|---|
| State and models | `models.rs` (`ApexState`, tabs, `jb_console` = `core_kit::CappedLines`), `frame.rs` (live frame slot) |
| Device discovery | `refresh.rs` (probe -> `apply_probe`), `device_ops.rs` (pair, tunnel, syslog), `tools.rs` (tunnel, IPA dump, Frida) |
| Mirror and capture | `mirror.rs` (go-ios stream, `MIRROR_SESSION` kill-on-stop), `capture.rs` (`CAPTURE_IN_FLIGHT` single flight, timeouts) |
| WDA control | `wda.rs` (forward under `WDA_FORWARD`, install, UI dump) |
| Input | `input.rs`: `InputBackend` chain WDA -> Frida HID -> CoreDevice HID -> go-ios |
| Bounty pipeline | `audit.rs` (gate), `exploit.rs` (Frida/SSH modules), `hunt.rs` (4 stages), `scan.rs`, `cairn.rs`, `proxy.rs` |
| Panel and tabs | `panel.rs` (tab bar and body), one file per tab: `scanner`, `overview`, `arsenal`, `intercept(+_flows)`, `repeater`, `intruder(+_results)`, `oast(+_feed)`, `sentinel(+_findings,+_detail)`, `jailbreak(+_device,+_apps)`, `advisories(+_detail)`, `fingerprint`, `correlation`, `bundle_intel`, `widgets` |

## mobile/ (sub-tab container)

| Concern | Files |
|---|---|
| Container and sub-tabs | `mod.rs` (`MobilePanel`, `render_mobile_panel`) |
| iPhone mirror | `mirror.rs` (toolbar as data: `Chip`, `DeviceAction`), `chassis.rs` (+`chassis_screens.rs`), `touch.rs` (press/ripple state, tested tap/swipe classifier) |
| Android | `android.rs`, `android_screen.rs` |
| Build, toolchain, gradle | `build.rs`, `toolchain.rs` (`checklist()` data), `gradle.rs`, `tool_cache.rs` (PATH probe cache) |
| Security suite | `security.rs` (+`_target`, `_cairn`, `_modules`, `_findings`) |

## Leak guards kept (do not remove when moving code)

- `live_frame` `FrameRetainer`/`painted` for every frame texture handed to gpui.
- `proc_guard`: `ProcessSession` (generation + kill on stop) for the mirror and the WDA forward,
  `SingleFlight` for screenshot capture, `Backoff` in `run_screen_reader`, `run_with_timeout` for go-ios.
- `jb_console` is a `CappedLines` ring (1000 lines, 200 rendered per frame).

## Shared helpers

- `panels/hidden_cmd.rs`: `hidden_cmd()` is `Command::new` with `CREATE_NO_WINDOW` on Windows; replaces ~25 copies of the cfg block.
- Input variants are the only real device divergence here (WDA, Frida, CoreDevice, go-ios). Simulator and vphone
  live in `panels/vphone.rs` and the engine; they have their own touch code, which can adopt `mobile/touch.rs`
  `classify` later. No `Device` trait was added: the iPhone-only flows do not duplicate across devices yet.
