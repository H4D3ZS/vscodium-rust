#!/usr/bin/env bash
# Build the vphone host-capture helper (macOS only).
# Produces ./vphone-hostcap, an arm64/x86_64 binary.
set -euo pipefail
DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
swiftc -O -parse-as-library "$DIR/main.swift" -o "$DIR/vphone-hostcap"
echo "built: $DIR/vphone-hostcap"
