#!/bin/sh
# Ratchet for clippy::too_many_lines (threshold in clippy.toml).
#   scripts/check-fn-length.sh <crate-dir> [--update]
# Collects "<crate-dir>/<file>:<fn>" entries for functions over the threshold and
# compares them with scripts/fn-allowlist.txt. New entries fail; entries that no
# longer violate are reported so they can be removed. `--update` rewrites this
# crate's entries but refuses to add any (the baseline may only shrink);
# `--generate` seeds a crate's baseline from scratch.
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"
CRATE=${1:?usage: check-fn-length.sh <crate-dir> [--update]}
MODE=${2:-check}
ALLOW=scripts/fn-allowlist.txt
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT
touch "$ALLOW"

# file:line of every over-long function in this crate. Paths are workspace-relative and
# other member crates built as dependencies are linted too, so keep only "$CRATE/...".
cargo clippy --manifest-path "$CRATE/Cargo.toml" --message-format=short \
  -- -W clippy::too_many_lines 2>&1 \
  | grep 'too many lines' | grep "^$CRATE/" | sed "s|^$CRATE/||" | cut -d: -f1,2 > "$TMP/hits" || true

: > "$TMP/current"
while IFS=: read -r file line; do
  name=$(awk -v n="$line" 'NR>=n && match($0,/fn [A-Za-z_][A-Za-z0-9_]*/) {print substr($0,RSTART+3,RLENGTH-3); exit}' "$CRATE/$file")
  echo "$CRATE/$file:${name:-?}" >> "$TMP/current"
done < "$TMP/hits"
sort "$TMP/current" > "$TMP/cur.s"
grep "^$CRATE/" "$ALLOW" | sort > "$TMP/base.s" || true

comm -13 "$TMP/base.s" "$TMP/cur.s" > "$TMP/new"
comm -23 "$TMP/base.s" "$TMP/cur.s" > "$TMP/gone"

if [ "$MODE" = "--update" ] || [ "$MODE" = "--generate" ]; then
  if [ "$MODE" = "--update" ] && [ -s "$TMP/new" ]; then
    echo "refusing to update: new over-long functions (the baseline may only shrink)"
    sed 's/^/  /' "$TMP/new"
    exit 1
  fi
  { grep -v "^$CRATE/" "$ALLOW" || true; cat "$TMP/cur.s"; } | sort > "$TMP/all"
  cp "$TMP/all" "$ALLOW"
  echo "fn-allowlist: $(wc -l < "$TMP/cur.s" | tr -d ' ') entries for $CRATE"
  exit 0
fi

if [ -s "$TMP/gone" ]; then
  echo "No longer over the limit (remove from $ALLOW, or run with --update):"
  sed 's/^/  /' "$TMP/gone"
fi
if [ -s "$TMP/new" ]; then
  echo "FAIL: functions over the length limit that are not in $ALLOW:"
  sed 's/^/  /' "$TMP/new"
  exit 1
fi
echo "check-fn-length ($CRATE): ok ($(wc -l < "$TMP/cur.s" | tr -d ' ') baselined)"
