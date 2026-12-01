#!/bin/sh
# Downloads Termux's proot build (GPLv2) and its two libraries, verifies each
# .deb against the SHA-256 in the Termux package index, and installs them as
# native libraries so Android lets the app execute them (W^X: only files in the
# APK's native-library dir are executable for apps targeting API 29+).
set -eu
REPO=https://packages.termux.dev/apt/termux-main
OUT="$(cd "$(dirname "$0")/.." && pwd)/android/app/src/main/jniLibs/arm64-v8a"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
curl -fsSL "$REPO/dists/stable/main/binary-aarch64/Packages" -o "$WORK/Packages"
mkdir -p "$OUT"
fetch() { # package
  path=$(awk -v p="$1" '$0=="Package: "p{f=1} f&&/^Filename: /{print $2; exit}' "$WORK/Packages")
  sum=$(awk -v p="$1" '$0=="Package: "p{f=1} f&&/^SHA256: /{print $2; exit}' "$WORK/Packages")
  curl -fsSL "$REPO/$path" -o "$WORK/$1.deb"
  [ "$(shasum -a 256 "$WORK/$1.deb" | cut -d' ' -f1)" = "$sum" ] || { echo "sha256 mismatch: $1" >&2; exit 1; }
  mkdir "$WORK/$1"
  (cd "$WORK/$1" && { tar xf "$WORK/$1.deb" 2>/dev/null || ar x "$WORK/$1.deb"; } && tar xf data.tar.*)
}
for pkg in proot libtalloc libandroid-shmem; do fetch "$pkg"; done
P="$WORK/proot/data/data/com.termux/files/usr"
L="data/data/com.termux/files/usr/lib"
cp "$P/bin/proot" "$OUT/libproot.so"
cp "$P/libexec/proot/loader" "$OUT/libproot-loader.so"
cp "$WORK"/libtalloc/$L/libtalloc.so.2.* "$OUT/libtalloc.so"
cp "$WORK/libandroid-shmem/$L/libandroid-shmem.so" "$OUT/libandroid-shmem.so"
chmod 755 "$OUT"/*.so
ls -l "$OUT"
