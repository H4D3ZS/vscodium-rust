#!/usr/bin/env bash
# Memory soak + perf budgets for src-native. See docs/soak.md.
#   scripts/soak.sh            short soak (~100 s)
#   scripts/soak.sh long       SOAK_MINUTES=30 (override: SOAK_MINUTES=10 scripts/soak.sh long)
#   scripts/soak.sh perf       timed budget tests (#[ignore]d, release only)
set -euo pipefail
cd "$(dirname "$0")/../src-native"
export CARGO_SHARED_DEPS="${CARGO_SHARED_DEPS:-0}"
case "${1:-short}" in
  short) exec cargo test --release --test soak -- --nocapture ;;
  long)  SOAK_MINUTES="${SOAK_MINUTES:-30}" exec cargo test --release --test soak -- --nocapture ;;
  perf)  exec cargo test --release --test perf_budgets -- --ignored --nocapture --test-threads=1 ;;
  *) echo "usage: $0 [short|long|perf]" >&2; exit 2 ;;
esac
