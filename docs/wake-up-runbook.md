# Wake-up runbook — the last two gated steps

Everything that could be verified without hardware or a credential is done,
committed, and reproducible. This is the short list of what's left, each of
which genuinely needs *you* (a device in hand / a password), plus the exact
steps so each takes minutes.

First, re-prove the whole device-free surface is green (optional sanity check):

```bash
scripts/verify-live.sh            # 8 self-contained checks
scripts/verify-live.sh --lemonade # + the AI-model check (reloads the default model)
```

---

## 1. OmniRoute routing (needs the dashboard password)

OmniRoute is installed and its gateway is live on `localhost:20128/v1`, but the
dashboard (`localhost:20128/dashboard` → `/login`) needs the password you set
during its first run. Once you have it, either:

**Option A — you make the key in the dashboard, I wire it.** Open the dashboard,
create an API key (and, if you want, a combo pinned to Anthropic so I never get
silently swapped to another provider — `priority` strategy, single
`{provider: "anthropic"}` target), paste the key to me.

**Option B — give me the password and I do it all** via OmniRoute's own API
(`POST /api/auth/login` → `POST /api/keys` → create the Anthropic-pinned combo).

Then the wiring is two lines in `~/.claude/settings.json` under `env` (verified
against the current Claude Code docs):

```json
{
  "env": {
    "ANTHROPIC_BASE_URL": "http://localhost:20128/v1",
    "ANTHROPIC_AUTH_TOKEN": "<the omniroute key>"
  }
}
```

Caveats worth knowing before flipping it: this disables Remote Control and voice
dictation while active, and if a combo is set to auto-failover it can route to a
non-Anthropic model when quota runs out — the Anthropic-pinned combo above
avoids that. `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1` is already set, so
telemetry/version checks won't leak around the gateway.

## 2. iOS device run — M2 (needs the jailbroken iPhone XR + USB)

The build-side and both control protocols are already verified device-free
(`ios_packaging`, `wda_client`, `ioscpy_bridge`). What needs the phone:

1. Plug in the XR, unlock, trust the host.
2. In the gpui app's mobile panel, the connected device should enumerate
   (`apex.rs::trigger_device_refresh` → usbmux). If not, that's the first real
   bug to chase and it needs the device present to see.
3. Start a mirror: either **"⚡ CoreDevice Mirror (iOS 17+)"** (note: the XR tops
   out at iOS 17.x, so this path applies only if it's on 17+; it opens an mpv
   window) or, since the XR is jailbroken, the **ioscpy** path once `ioscpyd` is
   installed from Sileo/Zebra (inline render, H.264). Watch the jb console / the
   `coredevice:mirror-log` events.
4. Known failure modes to expect and surface cleanly: device locked, DDI not
   mounted, CoreDevice "camera/mic in use" (error 9022). These are the real
   rung-6 items that can only be exercised with the device attached.

## 3. Android device run — M3 (needs the Android SDK + a device/emulator)

`.apk` static audit is already verified (`mobhunt_archive`). What needs the SDK +
device:

1. `emulator -list-avds` / `adb devices` must resolve — the Android dev modules
   (`android_sdk`, `logcat_service`, `scrcpy`) are all `#[cfg(feature="tauri")]`
   and shell out to these, so there is no pure-Rust slice to pre-verify.
2. Launch an AVD from the mobile panel, confirm logcat streams, install+run an
   APK, and run MobHunt against a real `.apk` on disk.

---

When you've done (1)'s password or plugged in a device for (2)/(3), hand it back
and the remaining work closes against real hardware/credentials immediately.
