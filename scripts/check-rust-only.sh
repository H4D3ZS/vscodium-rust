#!/bin/sh
# Fail if a tracked non-Rust code file (ts tsx jsx js mjs cjs py ps1 sh bat cmd
# swift go m mm c cpp h) exists outside the exceptions in
# scripts/rust-only-exceptions.txt. Every feature is pure Rust; dead or
# non-Rust code is deleted. An exception line is a path prefix ("dir/") or an
# exact file path, with a reason in a trailing "# comment".
# Stale exact-file exceptions (matching no tracked file) also fail, so the list only shrinks.
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"
LIST=scripts/rust-only-exceptions.txt
EXT='\.(ts|tsx|jsx|js|mjs|cjs|py|ps1|sh|bat|cmd|swift|go|m|mm|c|cpp|h)$'

git ls-files | grep -E "$EXT" | awk -v list="$LIST" '
  BEGIN {
    while ((getline line < list) > 0) {
      sub(/[ \t]*#.*$/, "", line); sub(/[ \t]+$/, "", line)
      if (line != "") { n++; ent[n] = line }
    }
  }
  {
    total++; ok = 0
    for (i = 1; i <= n; i++) {
      e = ent[i]
      if (substr(e, length(e)) == "/" ? index($0, e) == 1 : $0 == e) { ok = 1; used[i] = 1 }
    }
    if (!ok) { print "check-rust-only: " $0 " is non-Rust code outside the exceptions; port it to Rust or delete it" > "/dev/stderr"; bad = 1 }
  }
  END {
    for (i = 1; i <= n; i++)
      if (substr(ent[i], length(ent[i])) != "/" && !used[i]) { print "check-rust-only: stale exception \"" ent[i] "\" matches no tracked non-Rust file; remove it from " list > "/dev/stderr"; bad = 1 }
    if (bad) exit 1
    print "check-rust-only: ok (" total " non-Rust files, all excepted)"
  }'
