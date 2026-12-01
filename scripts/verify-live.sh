#!/usr/bin/env bash
# Run every on-demand live verification example in one pass — the reproducible
# proof of the whole device-independent surface across all four pillars. Each
# example builds a self-owned fixture (sockets / temp dirs / mock servers),
# exercises the real code path, and exits non-zero on any failed check.
#
# Usage:
#   scripts/verify-live.sh            # the 8 self-contained checks (no external deps)
#   scripts/verify-live.sh --lemonade # also run the AI-model check (needs Lemonade
#                                      # on :13305; it reloads the default model)
#
# NOT what this proves: the two hardware/credential-gated steps — physical
# iPhone/Android install-launch-mirror (M2/M3) and OmniRoute routing — which
# no amount of local verification can stand in for. Everything else is here.

set -u
cd "$(dirname "$0")/../crates/engine" || exit 2

# Self-contained: no server, no network, no device. Safe to run anywhere.
SELF_CONTAINED=(
  security_suite_live_verify      # Bundle Intel -> Proxy -> Correlation
  vega_dast_live_verify           # DAST SQLi + authorization gate
  intruder_oast_live_verify       # Intruder anomaly/grep + OAST callback
  mobhunt_live_verify             # mobile static audit
  mobhunt_archive_live_verify     # .ipa/.apk scan + H1 report + PoC
  ios_packaging_live_verify       # iOS build-side (.ipa packaging)
  wda_client_live_verify          # iOS control via WebDriverAgent
  ioscpy_bridge_live_verify       # native jailbreak mirror protocol
)

run=()
pass=()
fail=()

run_one() {
  local name="$1"
  echo ""
  echo "──────────────────────────────────────────────────────────────"
  echo "▶ $name"
  echo "──────────────────────────────────────────────────────────────"
  run+=("$name")
  if cargo run --quiet --example "$name"; then
    pass+=("$name")
  else
    fail+=("$name")
  fi
}

for ex in "${SELF_CONTAINED[@]}"; do
  run_one "$ex"
done

if [[ "${1:-}" == "--lemonade" ]]; then
  run_one lemonade_tuning_live_verify
fi

echo ""
echo "══════════════════════════════════════════════════════════════"
echo "live verification summary: ${#pass[@]}/${#run[@]} examples clean"
for n in "${pass[@]}"; do echo "  PASS  $n"; done
for n in "${fail[@]:-}"; do [[ -n "$n" ]] && echo "  FAIL  $n"; done
echo "══════════════════════════════════════════════════════════════"

[[ ${#fail[@]} -eq 0 ]] || exit 1
