# vphone-hostcap — a fast screenshot source for a vphone guest

The guest's own `screen.screenshot` re-encodes a full 1290×2796 JPEG on the
guest's 3 CPUs and sustains only **~6–8 fps**. The host (the Mac running the VM)
can capture the VM's **window** with ScreenCaptureKit at **~35 fps** — measured —
because it reads the already-composited framebuffer and never pays the guest's
per-frame encode.

`vphone-hostcap` sits in front of vphoned as a transparent proxy:

- `POST /v1/rpc {"method":"screen.screenshot"}` → the latest **host-captured**
  frame, in vphoned's own response shape, reporting the **guest's**
  width/height/coordinate_scale (read once from `device.screen`) so the client's
  tap-coordinate maths are unchanged.
- every other RPC (`input.*`, `device.*`, `screen.unlock`, `apps.*`, …) is
  forwarded verbatim to the real guest.

So the IDE just points its pairing code at the helper instead of the guest: fast
frames + working input, with no IDE change. As a bonus, host capture keeps
streaming even when the guest API briefly stalls, and it removes the screenshot
load from the guest entirely.

## Build

```bash
cargo build --release --manifest-path tools/vphone-hostcap/Cargo.toml   # macOS 14+; binary in tools/vphone-hostcap/target/release/
```

## Run (in the GUI login session)

ScreenCaptureKit needs a WindowServer connection and the Screen Recording
permission, so the helper must run in the **GUI login session**, not over plain
SSH (the helper opens it on start; a headless SSH process hits
`CGS_REQUIRE_INIT`). Launch it from Terminal.app on the Mac, or a LoginItem /
Aqua LaunchAgent:

```bash
vphone-hostcap <vm-name> <guest-url> <token> <listen-port>
# e.g.
vphone-hostcap aether-ios-rh http://127.0.0.1:38217 <token> 38300
```

Then pair the IDE to `http://<mac-lan-ip>:<listen-port>` with any token (the
helper authenticates to the guest with the token above; it does not re-check the
client's). Grant Screen Recording to the launching app once, the first time.

## Not yet wired

The IDE does not start this helper automatically yet — run it by hand, or add a
LaunchAgent. Auto-launch on "share on LAN" + pointing the generated pairing code
at the helper is the natural next step.
