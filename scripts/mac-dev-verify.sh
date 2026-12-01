#!/usr/bin/env bash
# Mac dev smoke check — Xcode sim helpers and the native Rust build.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

echo "==> Xcode / simctl"
DEV_DIR="$(xcode-select -p 2>/dev/null || true)"
if [[ -z "$DEV_DIR" ]]; then
  echo "FAIL: xcode-select not configured. Run: sudo xcode-select -s /Applications/Xcode.app"
  exit 1
fi
echo "    developer_dir=$DEV_DIR"
xcrun -find simctl >/dev/null
echo "    simctl OK"

echo "==> cargo check (src-native)"
(cd src-native && cargo check)

echo "==> iOS sim helper compile (swiftc/clang)"
CACHE="${HOME}/Library/Caches/com.hades.vscodium-rust/ios-simulator"
mkdir -p "$CACHE"
HELPERS="$ROOT/tools/ios-simulator/helpers"

swiftc -O \
  -F /Library/Developer/PrivateFrameworks \
  -F "${DEV_DIR}/Platforms/iPhoneSimulator.platform/Developer/Library/PrivateFrameworks" \
  -framework CoreImage -framework Foundation -framework IOSurface \
  "$HELPERS/sim-capture.swift" -o "$CACHE/sim-capture"

clang -fobjc-arc -O2 -framework Foundation -framework CoreGraphics \
  "$HELPERS/sim-input.m" -o "$CACHE/sim-input"

echo "    sim-capture + sim-input built in $CACHE"

echo "==> cargo build (src-native)"
(cd src-native && cargo build -q)

echo "OK — mac_dev stack verified"
