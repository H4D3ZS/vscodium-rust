# Driving a vphone guest from another machine

The iOS guest does not have to run on the machine you are looking at. The
capture loop, the input RPCs and the gestures all address a guest through its
API base URL, so a guest on a Mac can be driven from the Windows shell with no
difference in behaviour — only `Launch` is local-only.

This is the setup for showing the Windows IDE driving a Mac's guest without the
Mac's address appearing anywhere on screen.

## On the Mac (the host with the guest)

1. Open **vPhone (VM)** under DEVICES.
2. Type a device name in the **name this device…** field, e.g. `iPhone 15 Pro`.
   From then on that name is shown instead of the VM id — in the pill row, in
   the status line, and on the machine that attaches.
3. Turn **LAN: off** → **LAN: on**. This makes the *next* launch bind the guest
   API to every interface instead of loopback.
4. **Launch**, and wait for the guest to answer (a cold boot is minutes).
5. Press **Copy pairing**. The clipboard now holds one opaque code carrying the
   device name, the address and the bearer token.

Send that code to the Windows machine by any means you like — it is a single
line of base64, so a chat message or a paste buffer is enough.

## On the Windows machine (the one on camera)

1. Open **vPhone (VM)**. It will say there is no local guest, which is correct —
   Virtualization.framework is Apple-only.
2. Copy the pairing code into the clipboard.
3. Press **Attach**.

The guest appears under the device name from the code, starts streaming, and
takes taps, swipes, scrolls and the Home/Back/Switcher/Wake buttons exactly as a
local guest does.

## What is and is not on screen

- Shown: the device name you chose.
- Not shown anywhere: the host address, the port, the bearer token. The pairing
  code is base64, so even a frame-by-frame scrub of the recording yields no
  readable address, and nothing in the panel renders the URL.
- The code itself is a credential. Do not put it on screen.

## Performance over WiFi

Each frame is a full-resolution JPEG encoded inside the guest, so a network
guest is paced to ~15fps (`REMOTE_PACING_MS`) rather than taking frames as fast
as they come. Steady 15fps over WiFi looks better than 25fps in bursts, which is
what an unpaced stream degenerates into once the link saturates. For a slower
link, raise the pacing:

```rust
vphone_cli::manager().set_capture_pacing("iPhone 15 Pro", 150); // ~7fps
```

## Security, plainly

`LAN: on` binds the guest's control API to every interface on the Mac. The
bearer token is then the only thing between your LAN and full control of the
guest — input injection, app install/removal, the filesystem bridge. That is why
it is opt-in and off by default. Leave it off except while demoing, and launch a
fresh guest afterwards so the old token stops being useful.

## Getting your app onto the guest

The panel's **Install app** button picks an `.ipa`/`.app` and chooses the route
that can actually work, because the two available routes have different
requirements:

| Route | Needs | Keeps entitlements |
|-------|-------|--------------------|
| `ideviceinstaller` (installd — what Xcode does) | the tool on PATH, and the guest on *this* machine (usbmux is local) | no — installd re-checks the signature |
| vphoned `apps.install` | the guest's sshd, which arrives with the jailbreak bootstrap | yes — it re-signs and keeps `get-task-allow`, so the app stays debuggable |

Never `xcrun devicectl device install app`: it times out against these guests.

If installd refuses a bundle (unsigned, wrong entitlements) the vphoned route is
tried next, since it re-signs. And when `idevice_id -l` reports more than one
device, no UDID is guessed — installing into somebody's real phone because two
things were plugged in is not a failure mode worth having.

For a Flutter app driven from a Windows PC, the chain is:

1. Remote (SSH) panel → `flutter build ipa` **on the Mac** (iOS builds cannot
   happen on Windows at all).
2. Install app → the route chooser handles the rest.
3. Watch and drive it from the PC over the LAN attach.

`flutter devices` on the PC will never list the guest: Flutter's iOS discovery
runs through Xcode/CoreDevice and is macOS-only, and the guest's LAN surface is
vphoned's HTTP API rather than usbmux. On the Mac it *does* appear in
`xcrun devicectl list devices` and Xcode, under the VM's name.
