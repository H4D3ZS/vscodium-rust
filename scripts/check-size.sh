#!/bin/sh
# Fail if a tracked .rs file under src-native/src or crates/*/src exceeds
# MAX lines, unless listed in scripts/size-allowlist.txt ("<path> <ceiling>").
# Allowlisted files may not grow past their ceiling; the list may only shrink.
# `--generate` rewrites the allowlist from current sizes.
set -eu
MAX=500
ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"
ALLOW=scripts/size-allowlist.txt

list_files() { git ls-files 'src-native/src/*.rs' 'crates/*/src/*.rs' | sort; }
lines() { wc -l < "$1" | tr -d ' '; }
ceiling() { [ -f "$ALLOW" ] && awk -v p="$1" '$1==p {print $2}' "$ALLOW" || true; }

if [ "${1:-}" = "--generate" ]; then
  for f in $(list_files); do
    n=$(lines "$f")
    [ "$n" -gt "$MAX" ] && echo "$f $n"
  done > "$ALLOW"
  echo "wrote $ALLOW"
  exit 0
fi

fail=0
removable=""
for f in $(list_files); do
  [ -f "$f" ] || continue
  n=$(lines "$f")
  cap=$(ceiling "$f")
  if [ -z "$cap" ]; then
    if [ "$n" -gt "$MAX" ]; then
      echo "FAIL: $f has $n lines (> $MAX) and is not allowlisted"
      fail=1
    fi
  elif [ "$n" -gt "$cap" ]; then
    echo "FAIL: $f grew to $n lines (allowlist ceiling $cap)"
    fail=1
  elif [ "$n" -le "$MAX" ]; then
    removable="$removable$f ($n lines)
"
  elif [ "$n" -lt "$cap" ]; then
    echo "note: $f shrank to $n; lower its ceiling from $cap"
  fi
done

if [ -f "$ALLOW" ]; then
  while read -r path _; do
    [ -n "$path" ] || continue
    git ls-files --error-unmatch "$path" >/dev/null 2>&1 \
      || echo "note: $path no longer exists; remove it from $ALLOW"
  done < "$ALLOW"
fi

if [ -n "$removable" ]; then
  echo "Allowlisted files now <= $MAX lines (remove from $ALLOW):"
  printf '%s' "$removable" | sed 's/^/  /'
fi
[ "$fail" -eq 0 ] && echo "check-size: ok"
exit "$fail"
