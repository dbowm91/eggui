#!/usr/bin/env bash
# Build CodeGG for Linux arm64 inside a disposable Debian builder VM.
#
# Runs as root inside the guest, driven by `eggui-vm run` from ../build.sh.
# The VM's writable layer is keyed by workspace + image digest, so re-running
# the `builder` stage against the same work directory resumes the same cargo
# target directory instead of starting from scratch.
#
# Inputs (mounted read-write at /workspace):
#   /workspace/src/codegg/   clean `git archive` export of the pinned commit
#   /workspace/out/          artifact destination (host-visible)
#
# Outputs:
#   /workspace/out/codegg
#   /workspace/out/codegg-sandbox-helper
#   /workspace/out/build-info.txt   toolchain, invocation, timings, peak RSS
set -euo pipefail

export DEBIAN_FRONTEND=noninteractive
export TZ=UTC

RUST_VERSION=${RUST_VERSION:-1.89.0}
SHARE=/workspace
SRC="$SHARE/src/codegg"
OUT="$SHARE/out"
TARGET_DIR=/root/cargo-target
BUILD_INFO="$OUT/build-info.txt"

mark() { printf '=== [%s] %s epoch=%s\n' "$1" "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$(date +%s)"; }
t0=$(date +%s)

mkdir -p "$OUT"
: > "$BUILD_INFO"

mark start
uname -a | tee -a "$BUILD_INFO"
printf 'nproc=%s\n' "$(nproc)" | tee -a "$BUILD_INFO"
grep -E 'MemTotal|MemAvailable' /proc/meminfo | tee -a "$BUILD_INFO"
[ -d "$SRC" ] || { echo "missing source export at $SRC" >&2; exit 1; }
[ -f "$SRC/Cargo.lock" ] || { echo "missing Cargo.lock in $SRC (needed for --locked)" >&2; exit 1; }

# --- build dependencies -----------------------------------------------------
apt-get update -qq
apt-get install -y -qq --no-install-recommends \
    build-essential pkg-config libssl-dev libsqlite3-dev cmake \
    curl ca-certificates git xz-utils
mark apt-done "($(( $(date +%s) - t0 ))s)"

# --- pinned Rust toolchain --------------------------------------------------
curl -sSf --proto '=https' --tlsv1.2 https://sh.rustup.rs -o /tmp/rustup.sh
sh /tmp/rustup.sh -y --profile minimal --default-toolchain "$RUST_VERSION" --no-modify-path
rm -f /tmp/rustup.sh
export PATH=/root/.cargo/bin:$PATH
export CARGO_HOME=/root/.cargo
export RUSTUP_HOME=/root/.rustup

rustc --version | tee -a "$BUILD_INFO"
cargo --version | tee -a "$BUILD_INFO"
rustc -vV | tee -a "$BUILD_INFO"
mark rust-done "($(( $(date +%s) - t0 ))s)"

# --- build ------------------------------------------------------------------
# CodeGG's [profile.release] is lto="thin", codegen-units=1, strip=true. On a
# 6 vCPU VM that profile spent >75 min in the final crate alone. Both knobs are
# overridden on the command line so the source tree stays untouched.
CARGO_ARGS=(
    build --release --locked
    --bin codegg --bin codegg-sandbox-helper
    --config 'profile.release.lto=false'
    --config 'profile.release.codegen-units=16'
)
{
    echo
    echo "commit: $(cat "$OUT/codegg-commit.txt" 2>/dev/null || echo unknown)"
    echo "invocation: cargo ${CARGO_ARGS[*]}"
    echo
} >> "$BUILD_INFO"

cd "$SRC"
export CARGO_TARGET_DIR="$TARGET_DIR"

# Sample aggregate guest RSS (rustc codegen units run in parallel) and available
# memory while cargo runs. One sample every 5 s; the peak is what the README
# records.
SAMPLES="$OUT/memory-samples.txt"
: > "$SAMPLES"
sampler() {
    while :; do
        all=$(ps -eo rss= 2>/dev/null | awk '{s+=$1} END {printf "%d", s+0}')
        rustc_rss=$(ps -eo rss=,comm= 2>/dev/null | awk '$2 ~ /rustc/ {s+=$1} END {printf "%d", s+0}')
        avail=$(awk '/MemAvailable/ {print $2}' /proc/meminfo)
        printf '%s %s %s %s\n' "$(date +%s)" "$all" "$rustc_rss" "$avail" >> "$SAMPLES"
        sleep 5
    done
}
sampler &
SAMPLER_PID=$!
trap 'kill "$SAMPLER_PID" 2>/dev/null || true' EXIT

b0=$(date +%s)
mark cargo-build-start
cargo "${CARGO_ARGS[@]}"
b1=$(date +%s)
kill "$SAMPLER_PID" 2>/dev/null || true
trap - EXIT

echo "CARGO_BUILD_SECONDS=$((b1 - b0))" | tee -a "$BUILD_INFO"
awk 'BEGIN {a=0; r=0} {if ($2 > a) a=$2; if ($3 > r) r=$3} END {
    printf "peak_guest_rss_kib=%d\npeak_rustc_rss_kib=%d\n", a, r
}' "$SAMPLES" | tee -a "$BUILD_INFO"
mark cargo-build-done "($(( b1 - b0 ))s)"

# --- staged install ---------------------------------------------------------
install -m 0755 "$TARGET_DIR/release/codegg" "$OUT/codegg"
install -m 0755 "$TARGET_DIR/release/codegg-sandbox-helper" "$OUT/codegg-sandbox-helper"
ls -l "$OUT" | tee -a "$BUILD_INFO"
mark artifacts-copied "($(( $(date +%s) - t0 ))s)"

echo "--- codegg --version (inside builder VM) ---"
"$OUT/codegg" --version | tee -a "$BUILD_INFO"
echo "--- codegg host is available ---"
"$OUT/codegg" host --help 2>&1 | head -5 || true

mark done "total=$(( $(date +%s) - t0 ))s"
