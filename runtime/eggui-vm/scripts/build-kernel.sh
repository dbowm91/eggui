#!/usr/bin/env bash
# Kernel artifacts for the EggUI VM helper.
#
# Default mode (no arguments) is the documented development convenience: fetch
# the pinned Kata Containers 4.3.1 arm64 static tarball, verify the archive and
# the vmlinux member, and install it at artifacts/kernel/kernel.
#
# `--from-source` is the release path: fetch the exact Linux source archive and
# the pinned Containerization arm64 configuration, verify both digests, build
# the arm64 boot image, and install it only after the build and digest checks
# succeed. It runs on Linux (aarch64 natively, or x86_64 with an aarch64
# cross-compiler); it does not run on macOS.
#
# `--plan` prints both recipes and exits 0 without downloading, extracting,
# locking or building anything.
#
# Neither path updates the runtime manifest. The Rust runtime manager owns the
# pins; this script records the produced digest next to the artifact so the
# owner can update the manifest deliberately.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

# Development Kata pin (matches NOTICE.md and the runtime manifest).
KATA_URL="https://github.com/kata-containers/kata-containers/releases/download/4.3.1/kata-static-4.3.1-arm64.tar.zst"
KATA_TARBALL_SHA256="2c5bf7cde334ad5307d482f45cceda496f91c9b6b96f5278c47f4f4eac1bbae6"
KATA_MEMBER="opt/kata/share/kata-containers/vmlinux-6.18.56-208"
KATA_KERNEL_SHA256="dece388830720fe8bddb41552fff5f486240aeece5acc0aebc1812761e3e3f66"
KATA_KERNEL_SIZE=18883072

# Release source pin. linux-6.18.5.tar.xz is the source named by
# Containerization's kernel/Makefile at the pinned commit; the config is the
# arm64 config in that same tree. Both digests were read from the public
# artifacts (kernel.org's signed sha256sums.asc and the pinned commit).
KSOURCE_URL="https://cdn.kernel.org/pub/linux/kernel/v6.x/linux-6.18.5.tar.xz"
KSOURCE_SHA256="189d1f409cef8d0d234210e04595172df392f8cb297e14b447ed95720e2fd940"
KSOURCE_VERSION="6.18.5"
KCONFIG_URL="https://raw.githubusercontent.com/apple/containerization/7723232d1832e059f2a092bc3377f844ec7b3803/kernel/config-arm64"
KCONFIG_SHA256="dedb03de6d686534efbca3a90bac304721e818bd96bc421b4d2213724a4e260b"
CONTAINERIZATION_COMMIT="7723232d1832e059f2a092bc3377f844ec7b3803"
CONTAINERIZATION_SHORT="7723232d1832"
LOCALVERSION="-eggui-${CONTAINERIZATION_SHORT}"
DEFAULT_SOURCE_DATE_EPOCH=1767225600 # 2026-01-01T00:00:00Z

OUT_DIR="${OUT_DIR:-$ROOT/artifacts/kernel}"
OUT="$OUT_DIR/kernel"
LOCK_DIR="$OUT_DIR/.build.lock"

MODE=fetch
PLAN=0
WORK=""
TMP_OUT=""
LOCK_HELD=0

usage() {
    cat <<'EOF'
usage: build-kernel.sh [--from-source] [--plan]

  (no arguments)   fetch and verify the pinned Kata 4.3.1 development kernel
  --from-source    build Linux 6.18.5 from the pinned archive and the pinned
                   Containerization arm64 configuration (Linux host only)
  --plan           print both recipes and exit 0; do not download or build
  -h, --help       show this help

Environment:
  OUT_DIR                 output directory (default: artifacts/kernel)
  KATA_TARBALL            use a local Kata tarball instead of downloading
  KSOURCE_ARCHIVE         use a local linux-6.18.5.tar.xz
  KCONFIG                 use a local arm64 config instead of downloading
  CROSS_COMPILE           cross prefix (default: empty on arm64, aarch64-linux-gnu- on x86_64)
  JOBS                    parallel build jobs
  SOURCE_DATE_EPOCH       reproducible build timestamp (default: 1767225600)
EOF
}

die() {
    local code="$1"
    shift
    printf 'build-kernel: %s\n' "$*" >&2
    exit "$code"
}

sha256_file() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | awk '{print $1}'
    else
        shasum -a 256 "$1" | awk '{print $1}'
    fi
}

file_size() {
    if stat -c '%s' "$1" >/dev/null 2>&1; then
        stat -c '%s' "$1"
    else
        stat -f '%z' "$1"
    fi
}

cleanup() {
    local status=$?
    if [[ -n "${TMP_OUT:-}" && -e "${TMP_OUT:-}" ]]; then
        rm -f "$TMP_OUT"
    fi
    if [[ -n "${WORK:-}" && -d "${WORK:-}" ]]; then
        rm -rf "$WORK"
    fi
    if [[ "${LOCK_HELD:-0}" == "1" ]]; then
        rm -rf "$LOCK_DIR"
    fi
    return "$status"
}

acquire_lock() {
    mkdir -p "$OUT_DIR"
    if mkdir "$LOCK_DIR" 2>/dev/null; then
        printf '%s\n' "$$" > "$LOCK_DIR/pid"
    else
        local holder=""
        holder="$(cat "$LOCK_DIR/pid" 2>/dev/null || true)"
        if [[ -n "$holder" ]] && kill -0 "$holder" 2>/dev/null; then
            die 3 "another kernel build (pid $holder) holds $LOCK_DIR"
        fi
        rm -rf "$LOCK_DIR"
        mkdir "$LOCK_DIR" || die 3 "could not acquire $LOCK_DIR"
        printf '%s\n' "$$" > "$LOCK_DIR/pid"
    fi
    LOCK_HELD=1
}

print_plan() {
    cat <<EOF
eggui-vm kernel plan

Development fetch (default; works on macOS):
  source archive : $KATA_URL
  archive sha256 : $KATA_TARBALL_SHA256
  member         : $KATA_MEMBER
  member sha256  : $KATA_KERNEL_SHA256
  member size    : $KATA_KERNEL_SIZE bytes
  output         : $OUT
  steps          : download (or KATA_TARBALL) -> verify archive sha256 ->
                   zstd -d | tar member -> verify member sha256 and size ->
                   atomic install -> write $OUT.sha256
  lock           : $LOCK_DIR

Release from source (--from-source; Linux arm64 or Linux x86_64 cross host):
  kernel version : Linux $KSOURCE_VERSION
  source archive : $KSOURCE_URL
  archive sha256 : $KSOURCE_SHA256
  config         : $KCONFIG_URL
  config sha256  : $KCONFIG_SHA256
  pinned commit  : $CONTAINERIZATION_COMMIT (Apple Containerization)
  localversion   : $LOCALVERSION
  build timestamp: SOURCE_DATE_EPOCH (default $DEFAULT_SOURCE_DATE_EPOCH)
  build steps    : extract -> copy verified config -> make olddefconfig ->
                   make ARCH=arm64 Image (and vmlinux) -> verify ARM64 Image
                   magic -> atomic install -> write $OUT.sha256 and
                   $OUT.provenance
  installed file : arm64 arch/arm64/boot/Image, the image Virtualization.framework
                   boots (the ELF vmlinux is recorded but not installed)
  output         : $OUT
  lock           : $LOCK_DIR
  host           : $(uname -s)/$(uname -m); --from-source requires Linux
                   (aarch64 native, or x86_64 with CROSS_COMPILE=aarch64-linux-gnu-)
  prerequisites  : make, tar, xz, curl, aarch64 compiler, and the kernel build
                   dependencies the pinned config needs (bc, flex, bison, perl,
                   OpenSSL headers, pahole when configured)

Neither mode edits the runtime manifest. Run --plan to inspect this without
touching the network or the artifacts directory.
EOF
}

install_artifact() {
    local source="$1"
    local digest size
    digest="$(sha256_file "$source")"
    size="$(file_size "$source")"
    printf '%s  kernel\n' "$digest" > "$OUT.sha256.new.$$"
    mv -f "$source" "$OUT"
    mv -f "$OUT.sha256.new.$$" "$OUT.sha256"
    printf 'kernel ready: %s\n' "$OUT"
    printf 'sha256: %s\n' "$digest"
    printf 'size: %s bytes\n' "$size"
}

fetch_kata() {
    command -v curl >/dev/null 2>&1 || die 2 "curl is required"
    command -v zstd >/dev/null 2>&1 || die 2 "zstd is required (brew install zstd)"
    command -v tar >/dev/null 2>&1 || die 2 "tar is required"
    acquire_lock
    WORK="$(mktemp -d "${TMPDIR:-/tmp}/eggui-kernel.XXXXXX")"
    mkdir -p "$WORK/extract"

    if [[ -n "${KATA_TARBALL:-}" ]]; then
        printf 'using local tarball %s\n' "$KATA_TARBALL"
        cp "$KATA_TARBALL" "$WORK/kata.tar.zst" || die 1 "could not read KATA_TARBALL"
    else
        printf 'fetching %s\n' "$KATA_URL"
        curl --fail --location --silent --show-error \
            --output "$WORK/kata.tar.zst" "$KATA_URL" || die 1 "download failed"
    fi

    local actual
    actual="$(sha256_file "$WORK/kata.tar.zst")"
    [[ "$actual" == "$KATA_TARBALL_SHA256" ]] || die 1 \
        "tarball digest mismatch: expected $KATA_TARBALL_SHA256, got $actual"

    printf 'extracting %s\n' "$KATA_MEMBER"
    zstd --decompress --stdout "$WORK/kata.tar.zst" \
        | tar --extract --file - --directory "$WORK/extract" "$KATA_MEMBER"

    local member="$WORK/extract/$KATA_MEMBER"
    [[ -f "$member" ]] || die 1 "tarball did not contain $KATA_MEMBER"
    actual="$(sha256_file "$member")"
    [[ "$actual" == "$KATA_KERNEL_SHA256" ]] || die 1 \
        "kernel digest mismatch: expected $KATA_KERNEL_SHA256, got $actual"
    actual="$(file_size "$member")"
    [[ "$actual" == "$KATA_KERNEL_SIZE" ]] || die 1 \
        "kernel size mismatch: expected $KATA_KERNEL_SIZE, got $actual"

    TMP_OUT="$OUT.new.$$"
    install -m 0644 "$member" "$TMP_OUT"
    install_artifact "$TMP_OUT"
    TMP_OUT=""
}

build_from_source() {
    [[ "$(uname -s)" == "Linux" ]] || die 2 \
        "--from-source requires Linux (this host is $(uname -s)); use --plan or build in a Linux CI job"
    command -v make >/dev/null 2>&1 || die 2 "make is required"
    command -v curl >/dev/null 2>&1 || die 2 "curl is required"
    command -v tar >/dev/null 2>&1 || die 2 "tar is required"
    command -v xz >/dev/null 2>&1 || die 2 "xz is required to unpack the kernel source"
    command -v od >/dev/null 2>&1 || die 2 "od is required to check the arm64 Image magic"

    local host_arch
    host_arch="$(uname -m)"
    case "$host_arch" in
        aarch64|arm64) CROSS_COMPILE="${CROSS_COMPILE:-}" ;;
        x86_64|amd64) CROSS_COMPILE="${CROSS_COMPILE:-aarch64-linux-gnu-}" ;;
        *) die 2 "unsupported build host: $host_arch" ;;
    esac
    local cc="${CROSS_COMPILE}gcc"
    command -v "$cc" >/dev/null 2>&1 || die 2 \
        "compiler $cc not found; install the aarch64 cross toolchain or set CROSS_COMPILE"

    local epoch="${SOURCE_DATE_EPOCH:-$DEFAULT_SOURCE_DATE_EPOCH}"
    [[ "$epoch" =~ ^[0-9]+$ ]] || die 2 "SOURCE_DATE_EPOCH must be an integer"
    local build_timestamp
    build_timestamp="$(date -u -d "@$epoch" '+%Y-%m-%d %H:%M:%S UTC')" || die 2 \
        "could not format SOURCE_DATE_EPOCH with GNU date"

    acquire_lock
    WORK="$(mktemp -d "${TMPDIR:-/tmp}/eggui-kernel-src.XXXXXX")"
    mkdir -p "$WORK/src" "$WORK/build"

    # Source archive: verify before extraction.
    local archive="$WORK/linux-$KSOURCE_VERSION.tar.xz"
    if [[ -n "${KSOURCE_ARCHIVE:-}" ]]; then
        printf 'using local source archive %s\n' "$KSOURCE_ARCHIVE"
        cp "$KSOURCE_ARCHIVE" "$archive" || die 1 "could not read KSOURCE_ARCHIVE"
    else
        printf 'fetching %s\n' "$KSOURCE_URL"
        curl --fail --location --silent --show-error --output "$archive" "$KSOURCE_URL" \
            || die 1 "kernel source download failed"
    fi
    local actual
    actual="$(sha256_file "$archive")"
    [[ "$actual" == "$KSOURCE_SHA256" ]] || die 1 \
        "source digest mismatch: expected $KSOURCE_SHA256, got $actual"

    # Config: verify before applying.
    local config="$WORK/config-arm64"
    if [[ -n "${KCONFIG:-}" ]]; then
        printf 'using local config %s\n' "$KCONFIG"
        cp "$KCONFIG" "$config" || die 1 "could not read KCONFIG"
    else
        printf 'fetching %s\n' "$KCONFIG_URL"
        curl --fail --location --silent --show-error --output "$config" "$KCONFIG_URL" \
            || die 1 "kernel config download failed"
    fi
    actual="$(sha256_file "$config")"
    [[ "$actual" == "$KCONFIG_SHA256" ]] || die 1 \
        "config digest mismatch: expected $KCONFIG_SHA256, got $actual"

    printf 'extracting Linux %s\n' "$KSOURCE_VERSION"
    tar --extract --xz --file "$archive" --directory "$WORK/src" --strip-components=1 \
        || die 1 "could not extract the kernel source"
    cp "$config" "$WORK/build/.config"

    local jobs="${JOBS:-}"
    if [[ -z "$jobs" ]]; then
        jobs="$(getconf _NPROCESSORS_ONLN 2>/dev/null || echo 1)"
    fi
    [[ "$jobs" =~ ^[0-9]+$ && "$jobs" -gt 0 ]] || die 2 "JOBS must be a positive integer"

    printf 'configuring (olddefconfig)\n'
    make -C "$WORK/src" O="$WORK/build" ARCH=arm64 CROSS_COMPILE="$CROSS_COMPILE" \
        olddefconfig || die 4 "kernel olddefconfig failed"

    printf 'building arm64 Image and vmlinux with %s jobs (fixed build timestamp %s)\n' \
        "$jobs" "$build_timestamp"
    make -C "$WORK/src" O="$WORK/build" ARCH=arm64 CROSS_COMPILE="$CROSS_COMPILE" \
        -j"$jobs" Image vmlinux LOCALVERSION="$LOCALVERSION" \
        KBUILD_BUILD_USER=eggui KBUILD_BUILD_HOST=build.eggui.invalid \
        KBUILD_BUILD_TIMESTAMP="$build_timestamp" || die 4 "kernel build failed"

    local image="$WORK/build/arch/arm64/boot/Image"
    local elf="$WORK/build/vmlinux"
    [[ -f "$image" ]] || die 4 "kernel build produced no arch/arm64/boot/Image"
    [[ -f "$elf" ]] || die 4 "kernel build produced no vmlinux ELF"
    local magic
    magic="$(dd if="$image" bs=1 skip=56 count=4 2>/dev/null | od -An -tx1 | tr -d ' \n' || true)"
    [[ "$magic" == "41524d64" ]] || die 4 \
        "built file does not have the arm64 Image magic (found ${magic:-none})"

    TMP_OUT="$OUT.new.$$"
    install -m 0644 "$image" "$TMP_OUT"
    local digest size elf_digest
    digest="$(sha256_file "$TMP_OUT")"
    size="$(file_size "$TMP_OUT")"
    elf_digest="$(sha256_file "$elf")"

    {
        printf 'artifact: kernel\n'
        printf 'recipe: build-kernel.sh --from-source\n'
        printf 'kernel_version: %s\n' "$KSOURCE_VERSION"
        printf 'source_url: %s\n' "$KSOURCE_URL"
        printf 'source_sha256: %s\n' "$KSOURCE_SHA256"
        printf 'config_url: %s\n' "$KCONFIG_URL"
        printf 'config_sha256: %s\n' "$KCONFIG_SHA256"
        printf 'recipe_url: https://github.com/apple/containerization/blob/%s/kernel/build.sh\n' "$CONTAINERIZATION_COMMIT"
        printf 'containerization_commit: %s\n' "$CONTAINERIZATION_COMMIT"
        printf 'containerization_short: %s\n' "$CONTAINERIZATION_SHORT"
        printf 'localversion: %s\n' "$LOCALVERSION"
        printf 'source_date_epoch: %s\n' "$epoch"
        printf 'build_timestamp: %s\n' "$build_timestamp"
        printf 'build_command: make -C <source> O=<build> ARCH=arm64 CROSS_COMPILE=%s -j%s Image vmlinux LOCALVERSION=%s KBUILD_BUILD_TIMESTAMP=%q\n' \
            "$CROSS_COMPILE" "$jobs" "$LOCALVERSION" "$build_timestamp"
        printf 'compiler: %s\n' "$("$cc" --version 2>/dev/null | head -1)"
        printf 'make: %s\n' "$(make --version 2>/dev/null | head -1)"
        printf 'host: %s %s\n' "$(uname -s)" "$(uname -m)"
        printf 'artifact: %s\n' "$OUT"
        printf 'artifact_sha256: %s\n' "$digest"
        printf 'artifact_size: %s\n' "$size"
        printf 'vmlinux_elf_sha256: %s\n' "$elf_digest"
        printf 'installed_from: arch/arm64/boot/Image\n'
    } > "$OUT.provenance.new.$$"

    printf '%s  kernel\n' "$digest" > "$OUT.sha256.new.$$"
    mv -f "$TMP_OUT" "$OUT"
    mv -f "$OUT.sha256.new.$$" "$OUT.sha256"
    mv -f "$OUT.provenance.new.$$" "$OUT.provenance"
    TMP_OUT=""
    printf 'kernel ready: %s\n' "$OUT"
    printf 'sha256: %s\n' "$digest"
    printf 'size: %s bytes\n' "$size"
    printf 'provenance: %s\n' "$OUT.provenance"
}

while [[ $# -gt 0 ]]; do
    case "$1" in
        --from-source) MODE=source ;;
        --plan) PLAN=1 ;;
        -h|--help) usage; exit 0 ;;
        *) usage >&2; die 64 "unknown argument: $1" ;;
    esac
    shift
done

if [[ "$PLAN" -eq 1 ]]; then
    print_plan
    exit 0
fi

trap cleanup EXIT

if [[ "$MODE" == "source" ]]; then
    build_from_source
else
    fetch_kata
fi
