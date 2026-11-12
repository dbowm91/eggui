#!/usr/bin/env bash
# Build, Developer ID sign, verify and notarize the EggUI VM helper.
#
# The development path stays `scripts/build.sh` (ad-hoc signing, no identity).
# This script is the release path:
#
#   1. build through scripts/build.sh, preserving any previous signed helper;
#   2. copy that binary to a temporary path and sign it there with a Developer
#      ID Application identity, the hardened runtime, a secure timestamp and
#      ONLY signing/vz.entitlements;
#   3. verify the signature, the hardened-runtime flag and the exact
#      entitlement set;
#   4. submit the signed binary to notarytool, poll with a bounded deadline,
#      assess it with spctl, and move it into place only after those checks.
#
# A failure restores the previous helper. A good binary is never replaced by an
# unsigned or unverified one.
#
# `--check` is read-only: it reports the signing identity, notary profile and
# Xcode/Command Line Tools it needs, without building, signing or notarizing
# anything. It exits 0 only when every prerequisite is present.
#
# The signed helper is a bare Mach-O executable. `stapler` supports UDIF disk
# images, code-signed executable bundles and signed flat installer packages,
# not bare executables, so this script does not claim a stapled ticket for the
# bare helper; the notarization ticket is checked online by Gatekeeper. A
# future distribution bundle can add a staple step once the packaging vehicle
# is decided (Coding 007 plan section 3).
#
# Exit codes (release path):
#   64 usage
#   65 preflight/identity/profile failure
#   66 build failure
#   67 signing failure
#   68 signature/entitlement verification failure
#   69 notarization submission/info failure
#   70 notarization rejected
#   71 notarization polling deadline exceeded
#   72 staple failure
#   73 spctl assessment failure
#   74 previous-helper restore failure
# `--check` uses 0 (ready) or 1 (something missing).
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

BINARY="$ROOT/.build/release/eggui-vm"
ENTITLEMENTS="$ROOT/signing/vz.entitlements"
DEFAULT_KEYCHAIN_PROFILE="${EGGUI_NOTARY_PROFILE:-eggui-notary}"
KEYCHAIN_SERVICE="com.apple.gke.notary.tool"

EX_USAGE=64
EX_PRECHECK=65
EX_BUILD=66
EX_SIGN=67
EX_VERIFY=68
EX_NOTARIZE=69
EX_REJECTED=70
EX_TIMEOUT=71
EX_STAPLE=72
EX_ASSESS=73
EX_RESTORE=74

CHECK_ONLY=0
SIGN_ONLY=0
IDENTITY_ARG=""
KEYCHAIN_PROFILE="$DEFAULT_KEYCHAIN_PROFILE"
NOTARY_TIMEOUT=1800
POLL_INTERVAL=15

IDENTITY_HASH=""
IDENTITY_CN=""
IDENTITY_COUNT=0
IDENTITY_DEVID_COUNT=0
IDENTITY_ERROR=""

TMP=""
TMPDIR_PATH=""
ZIPDIR=""
BACKUP=""
COMMITTED=0

CHECK_IDENTITY=""
CHECK_PROFILE=""
CHECK_codesign=""
CHECK_notarytool=""
CHECK_stapler=""
CHECK_ditto=""
CHECK_security=""
CHECK_spctl=""
CHECK_ENTITLEMENTS=""

usage() {
    cat <<'EOF'
usage: release.sh [--check] [--sign-only] [--identity <common-name>]
                  [--keychain-profile <profile>] [--timeout <seconds>]
                  [--poll-interval <seconds>]

  --check                  report missing prerequisites; change nothing
  --sign-only              sign and verify, but do not notarize
  --identity <name>        Developer ID Application common name (default:
                           first Developer ID Application identity found)
  --keychain-profile <p>   notarytool keychain profile (default: eggui-notary)
  --timeout <seconds>      notarization polling deadline (default: 1800)
  --poll-interval <n>      seconds between notarization polls (default: 15)
  -h, --help               show this help

The script prints only the selected identity's common name. It never prints a
certificate fingerprint, serial number, team identifier or credential.
EOF
}

die() {
    local code="$1"
    shift
    printf 'release: %s\n' "$*" >&2
    exit "$code"
}

sha256_file() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | awk '{print $1}'
    else
        shasum -a 256 "$1" | awk '{print $1}'
    fi
}

is_bare_macho() {
    [[ -f "$1" ]] || return 1
    file "$1" 2>/dev/null | grep -q 'Mach-O'
}

cleanup() {
    local status=$?
    if [[ -n "${TMPDIR_PATH:-}" && -d "$TMPDIR_PATH" ]]; then
        rm -rf "$TMPDIR_PATH"
    fi
    if [[ -n "${ZIPDIR:-}" && -d "$ZIPDIR" ]]; then
        rm -rf "$ZIPDIR"
    fi
    if [[ -n "${BACKUP:-}" && -f "$BACKUP" ]]; then
        if [[ "${COMMITTED:-0}" == "1" ]]; then
            rm -f "$BACKUP"
        else
            if ! mv -f "$BACKUP" "$BINARY"; then
                printf 'release: could not restore previous helper from %s\n' "$BACKUP" >&2
                exit "$EX_RESTORE"
            fi
        fi
    fi
    return "$status"
}

select_identity() {
    local line hash cn requested exact_matches substring_matches
    requested="${IDENTITY_ARG:-}"
    exact_matches=0
    substring_matches=0
    IDENTITY_HASH=""
    IDENTITY_CN=""
    IDENTITY_ERROR=""
    IDENTITY_COUNT=0
    IDENTITY_DEVID_COUNT=0

    # `security find-identity -v -p codesigning` prints one line per identity:
    #   N) <SHA-1> "Common Name"
    # Keep the hash only for codesign's --sign argument; never print it.
    while IFS= read -r line; do
        if [[ "$line" =~ ^[[:space:]]*[0-9]+\)[[:space:]]+([0-9A-Fa-f]{40})[[:space:]]+\"(.*)\"[[:space:]]*$ ]]; then
            hash="${BASH_REMATCH[1]}"
            cn="${BASH_REMATCH[2]}"
            IDENTITY_COUNT=$((IDENTITY_COUNT + 1))
            case "$cn" in
                "Developer ID Application:"*) IDENTITY_DEVID_COUNT=$((IDENTITY_DEVID_COUNT + 1)) ;;
            esac

            if [[ -n "$requested" ]]; then
                if [[ "$cn" == "$requested" ]]; then
                    exact_matches=$((exact_matches + 1))
                    IDENTITY_HASH="$hash"
                    IDENTITY_CN="$cn"
                elif [[ "$cn" == *"$requested"* ]]; then
                    substring_matches=$((substring_matches + 1))
                    if [[ "$exact_matches" -eq 0 ]]; then
                        IDENTITY_HASH="$hash"
                        IDENTITY_CN="$cn"
                    fi
                fi
            elif [[ "$cn" == "Developer ID Application:"* && -z "$IDENTITY_HASH" ]]; then
                IDENTITY_HASH="$hash"
                IDENTITY_CN="$cn"
            fi
        fi
    done < <(security find-identity -v -p codesigning 2>/dev/null || true)

    if [[ -n "$requested" ]]; then
        if [[ "$exact_matches" -gt 1 ]]; then
            IDENTITY_HASH=""
            IDENTITY_CN=""
            IDENTITY_ERROR="identity '$requested' matches more than one certificate; use the exact common name"
        elif [[ "$exact_matches" -eq 0 && "$substring_matches" -gt 1 ]]; then
            IDENTITY_HASH=""
            IDENTITY_CN=""
            IDENTITY_ERROR="identity '$requested' is ambiguous; use the exact common name"
        elif [[ "$exact_matches" -eq 0 && "$substring_matches" -eq 0 ]]; then
            IDENTITY_ERROR="no code-signing identity matches '$requested'"
        fi
    elif [[ "$IDENTITY_DEVID_COUNT" -gt 1 ]]; then
        IDENTITY_HASH=""
        IDENTITY_CN=""
        IDENTITY_ERROR="multiple Developer ID Application identities; pass --identity"
    fi

    if [[ -n "$IDENTITY_HASH" && "$IDENTITY_CN" != "Developer ID Application:"* ]]; then
        IDENTITY_ERROR="identity '$IDENTITY_CN' is not a Developer ID Application identity"
        IDENTITY_HASH=""
        IDENTITY_CN=""
    fi
}

check_identity() {
    if [[ -n "$IDENTITY_ERROR" ]]; then
        CHECK_IDENTITY="MISSING  $IDENTITY_ERROR"
        return 1
    fi
    if [[ -z "$IDENTITY_HASH" ]]; then
        if [[ "$IDENTITY_DEVID_COUNT" -eq 0 ]]; then
            CHECK_IDENTITY="MISSING  no 'Developer ID Application' identity in the keychain"
        else
            CHECK_IDENTITY="MISSING  identity discovery failed"
        fi
        return 1
    fi
    CHECK_IDENTITY="ok       $IDENTITY_CN"
}

profile_exists() {
    # notarytool stores keychain-profile credentials under the service
    # com.apple.gke.notary.tool with the account
    # com.apple.gke.notary.tool.saved-creds.<profile>. Older tool versions used
    # the bare profile name as the account; accept both, never print the item.
    local account="${KEYCHAIN_SERVICE}.saved-creds.${KEYCHAIN_PROFILE}"
    if security find-generic-password -s "$KEYCHAIN_SERVICE" -a "$account" \
        >/dev/null 2>&1; then
        return 0
    fi
    security find-generic-password -s "$KEYCHAIN_SERVICE" -a "$KEYCHAIN_PROFILE" \
        >/dev/null 2>&1
}

check_profile() {
    if profile_exists; then
        CHECK_PROFILE="ok       keychain profile '$KEYCHAIN_PROFILE' present (not exercised)"
        return 0
    fi
    CHECK_PROFILE="MISSING  no keychain profile '$KEYCHAIN_PROFILE' (service $KEYCHAIN_SERVICE)"
    return 1
}

check_tool() {
    local name="$1"
    local path
    case "$name" in
        notarytool|stapler)
            path="$(xcrun --find "$name" 2>/dev/null || true)"
            ;;
        *)
            path="$(command -v "$name" 2>/dev/null || true)"
            ;;
    esac
    if [[ -z "$path" ]]; then
        printf -v "CHECK_${name}" 'MISSING  %s not found' "$name"
        return 1
    fi
    printf -v "CHECK_${name}" 'ok       %s' "$path"
    return 0
}

check_entitlements() {
    local json
    if [[ ! -f "$ENTITLEMENTS" ]]; then
        CHECK_ENTITLEMENTS="MISSING  $ENTITLEMENTS"
        return 1
    fi
    json="$(plutil -convert json -o - "$ENTITLEMENTS" 2>/dev/null || true)"
    if [[ "$json" == '{"com.apple.security.virtualization":true}' ]]; then
        CHECK_ENTITLEMENTS="ok       only com.apple.security.virtualization"
        return 0
    fi
    CHECK_ENTITLEMENTS="MISSING  entitlement set is not exactly com.apple.security.virtualization"
    return 1
}

print_check() {
    local missing=0
    printf 'eggui-vm release preflight (read-only)\n\n'
    printf '  %-18s %s\n' "signing identity" "$CHECK_IDENTITY"
    printf '  %-18s %s\n' "notary profile" "$CHECK_PROFILE"
    printf '  %-18s %s\n' "codesign" "$CHECK_codesign"
    printf '  %-18s %s\n' "notarytool" "$CHECK_notarytool"
    printf '  %-18s %s\n' "stapler" "$CHECK_stapler"
    printf '  %-18s %s\n' "ditto" "$CHECK_ditto"
    printf '  %-18s %s\n' "security" "$CHECK_security"
    printf '  %-18s %s\n' "spctl" "$CHECK_spctl"
    printf '  %-18s %s\n' "entitlements" "$CHECK_ENTITLEMENTS"
    printf '\n  %-18s %s\n' "xcode-select" "$(xcode-select -p 2>/dev/null || echo 'not found')"
    printf '  %-18s %s\n' "helper artifact" "$([[ -f "$BINARY" ]] && echo "$BINARY" || echo 'absent (release.sh builds it)')"

    if [[ "$CHECK_IDENTITY" == MISSING* ]]; then missing=$((missing + 1)); fi
    if [[ "$CHECK_PROFILE" == MISSING* ]]; then missing=$((missing + 1)); fi
    if [[ "$CHECK_codesign" == MISSING* ]]; then missing=$((missing + 1)); fi
    if [[ "$CHECK_notarytool" == MISSING* ]]; then missing=$((missing + 1)); fi
    if [[ "$CHECK_stapler" == MISSING* ]]; then missing=$((missing + 1)); fi
    if [[ "$CHECK_ditto" == MISSING* ]]; then missing=$((missing + 1)); fi
    if [[ "$CHECK_security" == MISSING* ]]; then missing=$((missing + 1)); fi
    if [[ "$CHECK_spctl" == MISSING* ]]; then missing=$((missing + 1)); fi
    if [[ "$CHECK_ENTITLEMENTS" == MISSING* ]]; then missing=$((missing + 1)); fi

    printf '\n'
    if [[ "$missing" -eq 0 ]]; then
        printf 'result: ready for a release build\n'
    else
        printf 'result: %d prerequisite(s) missing\n' "$missing"
    fi
}

run_check() {
    select_identity
    check_identity || true
    check_profile || true
    check_tool codesign || true
    check_tool notarytool || true
    check_tool stapler || true
    check_tool ditto || true
    check_tool security || true
    check_tool spctl || true
    check_entitlements || true
    print_check
    if [[ "$CHECK_IDENTITY" == MISSING* || "$CHECK_PROFILE" == MISSING* ||
          "$CHECK_codesign" == MISSING* || "$CHECK_notarytool" == MISSING* ||
          "$CHECK_stapler" == MISSING* || "$CHECK_ditto" == MISSING* ||
          "$CHECK_security" == MISSING* || "$CHECK_spctl" == MISSING* ||
          "$CHECK_ENTITLEMENTS" == MISSING* ]]; then
        exit 1
    fi
    exit 0
}

require_tool() {
    local name="$1"
    local path
    case "$name" in
        notarytool|stapler)
            path="$(xcrun --find "$name" 2>/dev/null || true)"
            ;;
        *)
            path="$(command -v "$name" 2>/dev/null || true)"
            ;;
    esac
    [[ -n "$path" ]] || die "$EX_PRECHECK" "$name not found"
}

require_preflight() {
    select_identity
    [[ -z "$IDENTITY_ERROR" ]] || die "$EX_PRECHECK" "$IDENTITY_ERROR"
    [[ -n "$IDENTITY_HASH" ]] || die "$EX_PRECHECK" \
        "no Developer ID Application identity; run release.sh --check"
    require_tool codesign
    require_tool ditto
    require_tool security
    [[ -f "$ENTITLEMENTS" ]] || die "$EX_PRECHECK" "missing $ENTITLEMENTS"
    local ent_json
    ent_json="$(plutil -convert json -o - "$ENTITLEMENTS" 2>/dev/null || true)"
    [[ "$ent_json" == '{"com.apple.security.virtualization":true}' ]] || die "$EX_PRECHECK" \
        "$ENTITLEMENTS is not exactly com.apple.security.virtualization"
    if [[ "$SIGN_ONLY" -eq 0 ]]; then
        require_tool notarytool
        require_tool stapler
        require_tool spctl
        profile_exists || die "$EX_PRECHECK" \
            "no notary keychain profile '$KEYCHAIN_PROFILE'; store one with xcrun notarytool store-credentials"
    fi
}

verify_signed() {
    local path="$1"
    local ent_json dv

    codesign --verify --deep --strict "$path" >/dev/null 2>&1 || die "$EX_VERIFY" \
        "codesign --verify --deep --strict failed"

    ent_json="$(codesign -d --entitlements :- "$path" 2>/dev/null \
        | plutil -convert json -o - - 2>/dev/null || true)"
    [[ "$ent_json" == '{"com.apple.security.virtualization":true}' ]] || die "$EX_VERIFY" \
        "signed helper does not carry exactly com.apple.security.virtualization"

    dv="$(codesign -dv --verbose=4 "$path" 2>&1 || true)"
    printf '%s\n' "$dv" | grep -q 'flags=.*runtime' || die "$EX_VERIFY" \
        "signed helper is missing the hardened runtime flag"
    printf '%s\n' "$dv" | grep -q '^Authority=Developer ID Application:' || die "$EX_VERIFY" \
        "signed helper is not signed by a Developer ID Application identity"
    printf '%s\n' "$dv" | grep -q '^Timestamp=' || die "$EX_VERIFY" \
        "signed helper has no secure timestamp"
}

poll_notarization() {
    local submission_id="$1"
    local deadline=$((SECONDS + NOTARY_TIMEOUT))
    local info_json status last_status="" failures=0

    while :; do
        if info_json="$(xcrun notarytool info "$submission_id" \
            --keychain-profile "$KEYCHAIN_PROFILE" --output-format json 2>/dev/null)"; then
            failures=0
            status="$(printf '%s' "$info_json" | plutil -extract status raw -o - - 2>/dev/null || true)"
            case "$status" in
                Accepted)
                    printf 'notarization: accepted (%s)\n' "$submission_id"
                    return 0
                    ;;
                Invalid|Rejected)
                    printf 'notarization: %s (%s)\n' "$status" "$submission_id" >&2
                    printf '  inspect with: xcrun notarytool log %s --keychain-profile %s\n' \
                        "$submission_id" "$KEYCHAIN_PROFILE" >&2
                    return "$EX_REJECTED"
                    ;;
                *)
                    if [[ "$status" != "$last_status" ]]; then
                        printf 'notarization: %s (%s)\n' "${status:-unknown}" "$submission_id"
                        last_status="$status"
                    fi
                    ;;
            esac
        else
            failures=$((failures + 1))
            if [[ "$failures" -ge 3 ]]; then
                printf 'notarization: notarytool info failed 3 times (%s)\n' "$submission_id" >&2
                return "$EX_NOTARIZE"
            fi
        fi

        if [[ "$SECONDS" -ge "$deadline" ]]; then
            printf 'notarization: deadline of %ss exceeded (%s)\n' \
                "$NOTARY_TIMEOUT" "$submission_id" >&2
            return "$EX_TIMEOUT"
        fi

        local remaining=$((deadline - SECONDS))
        local pause="$POLL_INTERVAL"
        if [[ "$pause" -gt "$remaining" ]]; then
            pause="$remaining"
        fi
        [[ "$pause" -gt 0 ]] || pause=1
        sleep "$pause"
    done
}

notarize() {
    local path="$1"
    local zip="$ZIPDIR/eggui-vm.zip"
    local submit_json submission_id

    mkdir -p "$ZIPDIR"
    ditto -c -k --keepParent "$path" "$zip" || die "$EX_NOTARIZE" \
        "could not create the notarization archive"

    printf 'notarization: submitting %s\n' "$(basename "$path")"
    submit_json="$(xcrun notarytool submit "$zip" --keychain-profile "$KEYCHAIN_PROFILE" \
        --output-format json)" || die "$EX_NOTARIZE" \
        "notarytool submit failed; check the keychain profile and network"

    submission_id="$(printf '%s' "$submit_json" \
        | plutil -extract id raw -o - - 2>/dev/null || true)"
    [[ -n "$submission_id" ]] || die "$EX_NOTARIZE" "notarytool submit returned no submission id"
    printf 'notarization: submission %s\n' "$submission_id"

    poll_notarization "$submission_id" || exit $?

    if is_bare_macho "$path"; then
        printf 'staple: skipped — a bare Mach-O executable is not a stapler format\n'
        printf '        (stapler supports .app bundles, .dmg and .pkg; the ticket is checked online)\n'
    else
        xcrun stapler staple "$path" >/dev/null || die "$EX_STAPLE" "stapler staple failed"
        xcrun stapler validate "$path" >/dev/null || die "$EX_STAPLE" "stapler validate failed"
        printf 'staple: verified\n'
    fi

    if ! spctl --assess --type execute --verbose "$path" >/dev/null 2>&1; then
        die "$EX_ASSESS" "spctl --assess --type execute did not accept the helper"
    fi
    printf 'spctl: accepted\n'
}

while [[ $# -gt 0 ]]; do
    case "$1" in
        --check) CHECK_ONLY=1 ;;
        --sign-only) SIGN_ONLY=1 ;;
        --identity)
            [[ $# -ge 2 ]] || die "$EX_USAGE" "--identity requires a value"
            IDENTITY_ARG="$2"
            shift
            ;;
        --keychain-profile)
            [[ $# -ge 2 ]] || die "$EX_USAGE" "--keychain-profile requires a value"
            KEYCHAIN_PROFILE="$2"
            shift
            ;;
        --timeout)
            [[ $# -ge 2 && "$2" =~ ^[0-9]+$ && "$2" -gt 0 ]] || die "$EX_USAGE" \
                "--timeout requires a positive number of seconds"
            NOTARY_TIMEOUT="$2"
            shift
            ;;
        --poll-interval)
            [[ $# -ge 2 && "$2" =~ ^[0-9]+$ && "$2" -gt 0 ]] || die "$EX_USAGE" \
                "--poll-interval requires a positive number of seconds"
            POLL_INTERVAL="$2"
            shift
            ;;
        -h|--help) usage; exit 0 ;;
        *) usage >&2; die "$EX_USAGE" "unknown argument: $1" ;;
    esac
    shift
done

if [[ "$CHECK_ONLY" -eq 1 ]]; then
    run_check
fi

require_preflight

# Preserve any existing helper before build.sh replaces it. If anything after
# this point fails, cleanup() restores this copy.
if [[ -f "$BINARY" ]]; then
    BACKUP="$BINARY.pre-release.$$"
    cp -p "$BINARY" "$BACKUP" || die "$EX_PRECHECK" "could not preserve the existing helper"
fi
trap cleanup EXIT

"$ROOT/scripts/build.sh" || die "$EX_BUILD" "scripts/build.sh failed"
[[ -f "$BINARY" ]] || die "$EX_BUILD" "build.sh produced no $BINARY"

# Keep the basename `eggui-vm` while signing a temporary sibling. This keeps
# the code-signing identifier stable and keeps the final move on one filesystem.
TMPDIR_PATH="$(mktemp -d "$BINARY.release.XXXXXX")" || die "$EX_BUILD" \
    "could not create a temporary signing directory"
TMP="$TMPDIR_PATH/eggui-vm"
cp -p "$BINARY" "$TMP" || die "$EX_BUILD" "could not copy the built helper"

printf 'signing: %s\n' "$IDENTITY_CN"
codesign --force --options runtime --timestamp \
    --sign "$IDENTITY_HASH" --entitlements "$ENTITLEMENTS" "$TMP" \
    >/dev/null 2>&1 || die "$EX_SIGN" "Developer ID signing failed"

verify_signed "$TMP"
printf 'signature: verified; only com.apple.security.virtualization; hardened runtime\n'

if [[ "$SIGN_ONLY" -eq 1 ]]; then
    mv -f "$TMP" "$BINARY" || die "$EX_BUILD" "could not install the signed helper"
    COMMITTED=1
    printf 'signed: %s (not notarized)\n' "$BINARY"
    printf 'sha256: %s\n' "$(sha256_file "$BINARY")"
    exit 0
fi

ZIPDIR="$(mktemp -d "${TMPDIR:-/tmp}/eggui-release.XXXXXX")"
notarize "$TMP"

mv -f "$TMP" "$BINARY" || die "$EX_BUILD" "could not install the notarized helper"
COMMITTED=1
printf 'release helper: %s\n' "$BINARY"
printf 'identity: %s\n' "$IDENTITY_CN"
printf 'entitlements: com.apple.security.virtualization (only)\n'
printf 'sha256: %s\n' "$(sha256_file "$BINARY")"
