#!/bin/sh
# "Warnings must not increase" gate.
#   scripts/clippy-ratchet.sh <crate-dir> [--update]
# Counts default-lint clippy warnings for the crate and compares with the number in
# scripts/clippy-baseline/<name>.txt. A higher count fails; `--update` only lowers it.
# (clippy::too_many_lines is pedantic, so it is not counted here; see check-fn-length.sh.)
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"
CRATE=${1:?usage: clippy-ratchet.sh <crate-dir> [--update]}
MODE=${2:-check}
FILE="scripts/clippy-baseline/$(basename "$CRATE").txt"
mkdir -p scripts/clippy-baseline

# Lines like "<crate-dir>/src/x.rs:1:2: warning: ..." (workspace-relative). Other member
# crates built as dependencies are linted too, so count only this crate's files.
count=$(cargo clippy --manifest-path "$CRATE/Cargo.toml" --message-format=short 2>&1 \
  | grep "^$CRATE/" | grep -c '^[^ ]*:[0-9]*:[0-9]*: warning' || true)
base=$(cat "$FILE" 2>/dev/null || echo 0)

if [ "$MODE" = "--update" ]; then
  if [ "$count" -gt "$base" ] && [ -f "$FILE" ]; then
    echo "refusing to raise the baseline ($base -> $count)"
    exit 1
  fi
  echo "$count" > "$FILE"
  echo "clippy baseline for $CRATE: $count"
  exit 0
fi

if [ "$count" -gt "$base" ]; then
  echo "FAIL: $CRATE has $count clippy warnings, baseline is $base"
  exit 1
fi
[ "$count" -lt "$base" ] && echo "note: warnings dropped to $count; run --update to lower the baseline from $base"
echo "clippy-ratchet ($CRATE): ok ($count <= $base)"
