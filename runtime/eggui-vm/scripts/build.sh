#!/usr/bin/env bash
# Build and ad-hoc sign the EggUI VM helper.
#
# Ad-hoc signing is the development path. Release builds use Developer ID
# Application with the hardened runtime and the same entitlement; see README.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

CONFIGURATION="${CONFIGURATION:-release}"
BINARY=".build/${CONFIGURATION}/eggui-vm"
ENTITLEMENTS="signing/vz.entitlements"

swift build -c "$CONFIGURATION"

if [[ ! -f "$ENTITLEMENTS" ]]; then
    echo "missing $ENTITLEMENTS" >&2
    exit 1
fi

# Ad-hoc signing carries the entitlement locally. `--timestamp=none` keeps the
# build reproducible and avoids a network round trip.
codesign --force --sign - --timestamp=none --entitlements="$ENTITLEMENTS" "$BINARY"

# Fail the build if the entitlement did not stick.
if ! codesign -d --entitlements :- "$BINARY" 2>/dev/null | grep -q 'com.apple.security.virtualization'; then
    echo "signed binary is missing com.apple.security.virtualization" >&2
    exit 1
fi

echo "signed $BINARY"
codesign -d --entitlements :- "$BINARY" 2>&1
