#!/bin/sh
# Push `unified` to GitHub main ONLY if every gate passes. Stops at the first failure.
set -eu
cd "$(dirname "$0")/.."
fail() { echo "push-main: FAILED at: $1" >&2; exit 1; }

# Every member crate's tests (engine lib + acp_server, src-native, ls-*, kortex-*, ...) in one build.
log=$(mktemp)
cargo test --workspace >"$log" 2>&1 || { grep -E 'FAILED|panicked|^error' "$log" | head -20 >&2; fail "workspace tests"; }
grep '^test result' "$log" | awk '{p+=$4} END {print "push-main: " p " tests passed"}'
sh scripts/check-size.sh >/dev/null || fail "check-size"
# The same ratchets CI runs (fmt/clippy/fn-length may only shrink).
for c in crates/engine src-native crates/editor crates/core crates/terminal crates/sentinel crates/mobhunt crates/mobile-tools; do
  sh scripts/fmt-ratchet.sh "$c" >/dev/null || fail "fmt-ratchet $c"
  sh scripts/clippy-ratchet.sh "$c" >/dev/null || fail "clippy-ratchet $c"
  sh scripts/check-fn-length.sh "$c" >/dev/null || fail "fn-length $c"
done
sh scripts/check-rust-only.sh >/dev/null || fail "check-rust-only"
cargo audit -q >/dev/null 2>&1 || fail "cargo audit"
gitleaks git --no-banner --log-opts="github/main..unified" . >/dev/null 2>&1 || fail "gitleaks"
git push github unified:main
echo "push-main: pushed $(git rev-parse --short unified)"
