#!/bin/sh
# Push `unified` to GitHub main ONLY if every gate passes. Stops at the first failure.
set -eu
cd "$(dirname "$0")/.."
export CARGO_SHARED_DEPS=0
fail() { echo "push-main: FAILED at: $1" >&2; exit 1; }

(cd crates/engine && cargo test --lib 2>&1 | tee /dev/stderr | grep -q 'test result: ok') || fail "engine tests"
(cd crates/engine && cargo test --test acp_server 2>&1 | grep -q 'test result: ok') || fail "acp_server test"
(cd src-native && cargo test 2>&1 | grep -E '^test result' | grep -v ' 0 failed' | grep -q .) && fail "src-native tests"
sh scripts/check-size.sh >/dev/null || fail "check-size"
sh scripts/check-rust-only.sh >/dev/null || fail "check-rust-only"
for lock in src-native crates/engine; do
  cargo audit -q --file "$lock/Cargo.lock" >/dev/null 2>&1 || fail "cargo audit $lock"
done
gitleaks git --no-banner --log-opts="github/main..unified" . >/dev/null 2>&1 || fail "gitleaks"
git push github unified:main
echo "push-main: pushed $(git rev-parse --short unified)"
