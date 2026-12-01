#!/bin/sh
# `cargo fmt --check` with a ratchet: the tree is not yet rustfmt-clean and a
# repo-wide reformat would conflict with every open branch, so the number of
# unformatted hunks may not exceed scripts/fmt-baseline/<name>.txt (0 = strict).
#   scripts/fmt-ratchet.sh <crate-dir> [--update]
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"
CRATE=${1:?usage: fmt-ratchet.sh <crate-dir> [--update]}
MODE=${2:-check}
FILE="scripts/fmt-baseline/$(basename "$CRATE").txt"
mkdir -p scripts/fmt-baseline

count=$(cargo fmt --manifest-path "$CRATE/Cargo.toml" --check 2>&1 | grep -c '^Diff in' || true)
base=$(cat "$FILE" 2>/dev/null || echo 0)

if [ "$MODE" = "--update" ]; then
  if [ "$count" -gt "$base" ] && [ -f "$FILE" ]; then
    echo "refusing to raise the baseline ($base -> $count)"
    exit 1
  fi
  echo "$count" > "$FILE"
  echo "fmt baseline for $CRATE: $count"
  exit 0
fi

if [ "$count" -gt "$base" ]; then
  echo "FAIL: $CRATE has $count unformatted hunks, baseline is $base (run cargo fmt on your files)"
  exit 1
fi
[ "$count" -lt "$base" ] && echo "note: unformatted hunks dropped to $count; run --update to lower the baseline from $base"
echo "fmt-ratchet ($CRATE): ok ($count <= $base)"
