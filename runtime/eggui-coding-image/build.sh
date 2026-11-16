#!/usr/bin/env bash
# Build the pinned CodeGG coding image for EggUI (Coding 006).
#
# Every VM stage is a real Apple-Virtualization VM started through EggUI's own
# `eggui-vm run` helper (runtime/eggui-vm). There is no Docker, no BuildKit and
# no Apple `container` CLI in this path.
#
#   ./build.sh helper    copy + verify the helper binary into the work dir
#   ./build.sh source    export CodeGG at the pinned commit into the share
#   ./build.sh builder   VM A: rustup 1.89.0 + cargo build (resumable)
#   ./build.sh rootfs    VM B: node:22 assembly, agent user, rootfs tar.gz
#   ./build.sh import    import the produced rootfs tar.gz as an OCI image
#   ./build.sh verify    VM C: boot the image offline, content + host initialize
#   ./build.sh cleanup   drop the builder layer, homes, Swift build and tars
#   ./build.sh all       helper, source, builder, rootfs, import, verify, cleanup
#
# A stage that fails stops nothing else; re-running the same stage retries it.
# `builder` reuses the VM writable layer (keyed by workspace + image digest), so
# a second `builder` run resumes cargo instead of restarting it. Set
# BUILDER_FRESH=1 to delete the layer first and measure a clean build.
#
# Inputs are pinned: CodeGG commit, rustc, node:22-bookworm-slim, vminit and
# kernel. See README.md. The build never reads a provider credential and never
# writes one; the guest sees only /workspace and /run/eggui-seed from the host.
set -euo pipefail
export LC_ALL=C TZ=UTC

ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
WORK=${EGGUI_CODING_WORK:-/tmp/eggui-coding-006}
HELPER_SRC=${EGGUI_VM_HELPER:-$ROOT/../eggui-vm/.build/release/eggui-vm}
KERNEL=${EGGUI_VM_KERNEL:-/tmp/eggui-vm-spike/artifacts/opt/kata/share/kata-containers/vmlinux-6.18.56-208}
INITFS=${EGGUI_VM_INITFS:-ghcr.io/apple/containerization/vminit:0.54.0}

CODEGG_REPO=${CODEGG_REPO:-/Users/davidbowman/projects/codegg}
CODEGG_COMMIT=${CODEGG_COMMIT:-1d2d9dce2a52cbe0a89f6094075d0f6e4685f199}

BUILDER_IMAGE=${BUILDER_IMAGE:-docker.io/library/debian:bookworm-slim}
BASE_IMAGE=${BASE_IMAGE:-docker.io/library/node:22-bookworm-slim}
IMAGE_REF=${IMAGE_REF:-localhost/codegg-coding:0.1.0}
IMAGE_PLATFORM=${IMAGE_PLATFORM:-linux/arm64}

HELPER=$WORK/bin/eggui-vm
STORE=$WORK/store
WS=$WORK/ws
HOMES=$WORK/home
LOGS=$WORK/logs
LOCK=$WORK/.build.lock
HOLD_STDIN=$WORK/.stdin-hold
ROOTFS_WS=$WORK/rootfs-ws
VERIFY_WS=$WORK/empty-workspace

# VM sizing. ONE VM at a time on this host: 14 vCPU / 24 GiB, ~31 GiB free disk,
# swap nearly exhausted. The builder is bounded at 6 vCPU / 8 GiB.
BUILDER_CPUS=${BUILDER_CPUS:-6}
BUILDER_MEM_MB=${BUILDER_MEM_MB:-8192}
BUILDER_ROOTFS_MB=${BUILDER_ROOTFS_MB:-20480}
ROOTFS_CPUS=${ROOTFS_CPUS:-4}
ROOTFS_MEM_MB=${ROOTFS_MEM_MB:-4096}
ROOTFS_ROOTFS_MB=${ROOTFS_ROOTFS_MB:-8192}
VERIFY_CPUS=${VERIFY_CPUS:-2}
VERIFY_MEM_MB=${VERIFY_MEM_MB:-2048}

log() { printf '[%s] %s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$*"; }
die() { printf 'build.sh: %s\n' "$*" >&2; exit 1; }
require_file() { [ -f "$1" ] || die "missing $1 (run the earlier stage)"; }

free_mib() { df -m "$WORK" | awk 'NR==2 {print $4}'; }
# This host has ~30 GiB and the builder layer is the largest consumer. Refuse to
# start a stage with less than 8 GiB free so a truncated tar or image can never
# be produced; the failing category is "disk", not a corrupt artifact.
require_disk() {
    local free
    free=$(free_mib)
    [ "$free" -ge 8192 ] || die "free space ${free}MiB is below the 8192MiB floor; stopping before $1"
    log "free space ${free}MiB"
}

usage() { sed -n '2,23p' "$0" | sed 's/^# \{0,1\}//'; exit 64; }

setup_dirs() {
    mkdir -p "$WORK/bin" "$STORE" "$WS/src" "$WS/out" "$WS/guest" "$WS/seed" \
             "$HOMES" "$LOGS" "$ROOTFS_WS/out" "$ROOTFS_WS/guest" "$VERIFY_WS"
    if [ ! -p "$HOLD_STDIN" ]; then mkfifo "$HOLD_STDIN"; fi
    # stdin for every long guest stage: an open read/write FIFO never reaches
    # EOF, so the helper's stdin-EOF drain window never force-stops a build.
    exec 9<>"$HOLD_STDIN"
}

# One build at a time. `flock` is not shipped with macOS, so this is an atomic
# mkdir lock with a PID liveness check for crash recovery.
take_lock() {
    local pid
    if ! mkdir "$LOCK" 2>/dev/null; then
        pid=$(cat "$LOCK/pid" 2>/dev/null || true)
        if [ -n "${pid:-}" ] && kill -0 "$pid" 2>/dev/null; then
            die "another build holds $LOCK (pid $pid); one VM at a time"
        fi
        log "removing stale lock ${pid:-?}"
        rm -rf "$LOCK"
        mkdir "$LOCK" || die "cannot acquire $LOCK"
    fi
    printf '%s\n' "$$" > "$LOCK/pid"
    trap 'rm -rf "$LOCK"' EXIT
    trap 'rm -rf "$LOCK"; exit 130' INT
    trap 'rm -rf "$LOCK"; exit 143' TERM
}

vm_run() {
    # vm_run <stage> <image> <cpus> <mem-mb> <rootfs-mb> <network> <user> <guest-script> [helper args...]
    local stage=$1 image=$2 cpus=$3 mem=$4 rootfs=$5 network=$6 user=$7 script=$8
    shift 8
    local home="$HOMES/$stage.ext4" started ended
    local workspace=${VM_WORKSPACE:-$WS}
    started=$(date +%s)
    log "VM '$stage': image=$image cpus=$cpus mem=${mem}MiB rootfs=${rootfs}MiB net=$network user=$user"
    # `<&9` keeps stdin open (see setup_dirs); without it the helper reads EOF
    # immediately and force-stops the guest after --stdin-eof-grace-seconds.
    "$HELPER" run \
        --image "$image" \
        --image-store "$STORE" \
        --kernel "$KERNEL" \
        --initfs "$INITFS" \
        --workspace "$workspace" \
        --home "$home" \
        --home-size-mb 2048 \
        --cpus "$cpus" \
        --memory-mb "$mem" \
        --rootfs-size-mb "$rootfs" \
        --network "$network" \
        --user "$user" \
        --grace-seconds 30 \
        --stdin-eof-grace-seconds 60 \
        "$@" \
        -- /bin/bash "$script" <&9 2>&1 | tee "$LOGS/$stage.log"
    ended=$(date +%s)
    printf 'stage=%s wall_seconds=%s\n' "$stage" "$((ended - started))" | tee -a "$LOGS/stage-times.txt"
}

# The helper keys its writable layer by the canonical workspace path and the
# image digest. A marker recording whether this run started from an existing
# layer keeps a resumed build from ever being reported as a clean one.
workspace_key() {
    (cd "$1" && printf '%s' "$(pwd -P)") | shasum -a 256 | awk '{print substr($1, 1, 32)}'
}

builder_layer_mode() {
    local key
    key=$(workspace_key "$WS")
    if compgen -G "$STORE/eggui/workspaces/$key/*/writable.ext4" > /dev/null; then
        echo resume
    else
        echo clean
    fi
}

stage_guest_scripts() {
    cp "$ROOT"/guest/*.sh "$WS/guest/"
    chmod 0755 "$WS"/guest/*.sh
    cp "$ROOT"/guest/verify-image.sh "$WS/seed/verify-image.sh"
    chmod 0755 "$WS/seed/verify-image.sh"
}

# --- stages -----------------------------------------------------------------

stage_helper() {
    log "copying helper from $HELPER_SRC"
    require_file "$HELPER_SRC"
    cp "$HELPER_SRC" "$HELPER"
    chmod 0755 "$HELPER"
    codesign --verify --strict "$HELPER" || die "helper signature is not valid"
    codesign -d --entitlements :- "$HELPER" 2>&1 | tee "$LOGS/helper-entitlements.txt"
    "$HELPER" version --json | tee "$LOGS/helper-version.json"
}

stage_source() {
    local src="$WS/src/codegg" commit
    commit=$(git -C "$CODEGG_REPO" rev-parse "$CODEGG_COMMIT^{commit}") || die "unknown commit $CODEGG_COMMIT"
    [ "$commit" = "$CODEGG_COMMIT" ] || die "commit $CODEGG_COMMIT resolved to $commit"
    log "exporting CodeGG $commit from $CODEGG_REPO"
    rm -rf "$src"
    mkdir -p "$WS/src"
    git -C "$CODEGG_REPO" archive --prefix=codegg/ "$commit" | tar -x -C "$WS/src"
    # `git archive` stamps every file with the commit time. A resumed builder
    # layer keeps cargo fingerprints from an earlier commit whose artifacts are
    # newer than that timestamp, so cargo would reuse a stale rlib and fail on a
    # symbol the new tree added. Touching the export makes it newer than any
    # artifact, which is what a real checkout looks like to cargo.
    find "$src" -exec touch {} +
    [ -f "$src/Cargo.toml" ] || die "export has no Cargo.toml"
    [ -f "$src/Cargo.lock" ] || die "export has no Cargo.lock (needed for --locked)"
    [ ! -d "$src/.git" ] || die "export contains .git"
    [ ! -d "$src/target" ] || die "export contains target/"
    printf '%s\n' "$commit" > "$WS/out/codegg-commit.txt"
    du -sh "$src" | tee "$LOGS/source-export.txt"
    log "exported $(find "$src" -type f | wc -l | tr -d ' ') files"
}

stage_builder() {
    require_file "$WS/src/codegg/Cargo.toml"
    require_disk builder
    stage_guest_scripts
    local mode
    mode=$(builder_layer_mode)
    if [ "${BUILDER_FRESH:-0}" = "1" ] && [ "$mode" = "resume" ]; then
        log "BUILDER_FRESH=1: dropping the existing builder layer for a clean build"
        rm -rf "${STORE:?}/eggui/workspaces/$(workspace_key "$WS")"
        mode=$(builder_layer_mode)
    fi
    printf 'build_mode=%s\n' "$mode" | tee "$WS/out/build-mode.txt"
    rm -f "$WS/out/codegg" "$WS/out/codegg-sandbox-helper"
    vm_run builder "$BUILDER_IMAGE" "$BUILDER_CPUS" "$BUILDER_MEM_MB" "$BUILDER_ROOTFS_MB" nat root \
        /workspace/guest/build-codegg.sh
    printf 'build_mode=%s\n' "$mode" >> "$WS/out/build-info.txt"
    require_file "$WS/out/codegg"
    require_file "$WS/out/codegg-sandbox-helper"
    grep -q 'codegg' "$WS/out/build-info.txt" || die "builder did not record codegg --version"
    ls -l "$WS/out" | tee "$LOGS/builder-artifacts.txt"
    file "$WS/out/codegg" "$WS/out/codegg-sandbox-helper" | tee -a "$LOGS/builder-artifacts.txt" || true
}

stage_rootfs() {
    require_file "$WS/out/codegg"
    require_file "$WS/out/codegg-sandbox-helper"
    require_disk rootfs
    stage_guest_scripts
    rm -f "$WS/out/final-rootfs.tar.gz"
    # The assembly VM gets its own workspace (and therefore its own writable
    # layer), so a retry always assembles from the pristine base image instead
    # of layering on top of a half-finished previous attempt. The binaries are
    # hardlinked in, which costs no space.
    mkdir -p "$ROOTFS_WS/out" "$ROOTFS_WS/guest"
    ln -f "$WS/out/codegg" "$ROOTFS_WS/out/codegg" 2>/dev/null || cp "$WS/out/codegg" "$ROOTFS_WS/out/codegg"
    ln -f "$WS/out/codegg-sandbox-helper" "$ROOTFS_WS/out/codegg-sandbox-helper" 2>/dev/null \
        || cp "$WS/out/codegg-sandbox-helper" "$ROOTFS_WS/out/codegg-sandbox-helper"
    cp "$ROOT"/guest/prepare-rootfs.sh "$ROOTFS_WS/guest/prepare-rootfs.sh"
    rm -rf "${STORE:?}/eggui/workspaces/$(workspace_key "$ROOTFS_WS")"
    VM_WORKSPACE="$ROOTFS_WS" vm_run rootfs "$BASE_IMAGE" "$ROOTFS_CPUS" "$ROOTFS_MEM_MB" "$ROOTFS_ROOTFS_MB" nat root \
        /workspace/guest/prepare-rootfs.sh
    [ -f "$ROOTFS_WS/out/final-rootfs.tar.gz" ] || die "guest produced no rootfs tar.gz"
    mv -f "$ROOTFS_WS/out/final-rootfs.tar.gz" "$WS/out/final-rootfs.tar.gz"
    require_file "$WS/out/final-rootfs.tar.gz"
    gzip -t "$WS/out/final-rootfs.tar.gz" || die "rootfs tar.gz is corrupt"
    stat -f 'rootfs_tar_gz_bytes=%z' "$WS/out/final-rootfs.tar.gz" | tee "$LOGS/rootfs-size.txt"
    inspect_rootfs_tar "$WS/out/final-rootfs.tar.gz"
}

import_once() {
    local out=$1
    "$WORK/swift-build/debug/mkimage" create \
        --image-store "$STORE" \
        --ref "$IMAGE_REF" \
        --platform "$IMAGE_PLATFORM" \
        --rootfs "$WS/out/final-rootfs.tar.gz" \
        --label org.opencontainers.image.title=codegg-coding \
        --label org.opencontainers.image.version=0.1.0 \
        --label org.opencontainers.image.description="CodeGG with Node 22, Python 3 and build tooling" \
        --label org.opencontainers.image.source="https://github.com/eggstack/codegg" \
        --label org.opencontainers.image.revision="$CODEGG_COMMIT" \
        > "$out" 2> "$out.err" || { cat "$out.err" >&2; die "import failed (see $out.err)"; }
    cat "$out"
}

digest_of() {
    python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["digest"])' "$1"
}

stage_import() {
    require_disk import
    require_file "$WS/out/final-rootfs.tar.gz"
    build_importer
    import_once "$LOGS/import.json"
    local first second
    first=$(digest_of "$LOGS/import.json") || die "importer did not report a digest"
    # Importing the identical tar a second time must resolve to the identical
    # OCI index: it is the cheapest check that the importer is deterministic.
    import_once "$LOGS/import-again.json"
    second=$(digest_of "$LOGS/import-again.json") || die "second import reported no digest"
    [ "$first" = "$second" ] || die "two imports of one tar disagreed: $first vs $second"

    "$WORK/swift-build/debug/mkimage" inspect --image-store "$STORE" --ref "$IMAGE_REF" \
        > "$LOGS/image-inspect.json" 2> "$LOGS/image-inspect.err" \
        || { cat "$LOGS/image-inspect.err" >&2; die "inspect failed"; }
    cat "$LOGS/image-inspect.json"
    printf '%s\n' "$first" > "$WS/out/image-digest.txt"
    # Disk discipline: the tar.gz is an intermediate; the OCI layer in the store
    # is the durable artifact. The raw tar is already removed inside the guest.
    rm -f "$WS/out/final-rootfs.tar.gz"
    du -sh "$STORE" | tee "$LOGS/store-size.txt"
    log "image $IMAGE_REF digest=$first"
}

# Keep only the two binaries and the imported image: drop the builder writable
# layer (the multi-GB cargo target), every home image, the Swift build tree and
# any tar. Run after verify succeeds.
stage_cleanup() {
    log "removing build intermediates"
    rm -rf "$STORE/eggui/workspaces" "$HOMES" "$ROOTFS_WS" "$VERIFY_WS" \
           "$WORK/swift-build" "$WORK/swiftpm-cache"
    rm -f "$WS/out/final-rootfs.tar.gz"
    mkdir -p "$HOMES"
    ls -l "$WS/out" | tee "$LOGS/binary-artifacts.txt"
    du -sh "$STORE" | tee "$LOGS/store-size.txt"
    printf 'free_mib=%s\n' "$(free_mib)" | tee -a "$LOGS/store-size.txt"
}

stage_verify() {
    stage_guest_scripts
    rm -rf "$VERIFY_WS"
    # A fresh home per verification: a reused one carries caches from earlier
    # runs, and the "no cache in the image" check would then fail on state the
    # image never shipped.
    rm -f "$HOMES/verify.ext4"
    mkdir -p "$VERIFY_WS"
    local -a pin=()
    if [ -f "$WS/out/image-digest.txt" ]; then
        pin=(--image-digest "$(cat "$WS/out/image-digest.txt")")
    fi
    # Offline: the host protocol's `initialize` needs no network and no
    # provider. If it needed either, this stage would fail rather than
    # silently pass.
    VM_WORKSPACE="$VERIFY_WS" vm_run verify "$IMAGE_REF" "$VERIFY_CPUS" "$VERIFY_MEM_MB" 4096 none root \
        /run/eggui-seed/verify-image.sh \
        --seed-dir "$WS/seed" "${pin[@]}"
    grep -q '^VERIFY-DONE$' "$LOGS/verify.log" || die "verify-image.sh did not reach VERIFY-DONE"
    grep -q '"apiVersion":1' "$LOGS/verify.log" || die "host initialize response missing"
}

# Host-side rootfs content gate. Runs before any import so a bad tar never
# becomes an image. The listing is read once and reused.
inspect_rootfs_tar() {
    local tar=$1 listing="$LOGS/rootfs-listing.txt"
    log "listing rootfs tar (reads the whole archive once)"
    tar -tzf "$tar" > "$listing"
    printf 'rootfs_entries=%s\n' "$(wc -l < "$listing" | tr -d ' ')" | tee -a "$LOGS/rootfs-size.txt"

    local required=(
        './usr/local/bin/codegg'
        './usr/local/bin/codegg-sandbox-helper'
        './usr/local/bin/node'
        './usr/bin/python3'
        './usr/bin/git'
        './usr/bin/rg'
        './home/agent/'
        './workspace/'
        './etc/passwd'
    )
    local path
    for path in "${required[@]}"; do
        case "$path" in
            './home/agent/')
                grep -qE '^\./home/agent/?$' "$listing" || die "rootfs is missing $path"
                ;;
            './workspace/')
                grep -qE '^\./workspace/?$' "$listing" || die "rootfs is missing $path"
                ;;
            *)
                grep -qxF "$path" "$listing" || die "rootfs is missing $path"
                ;;
        esac
    done

    # Forbidden: credentials, agent state, build caches, host shares, and any
    # content under the workspace mount or the guest runtime dirs.
    local forbidden
    forbidden=$(cat <<'EOF'
^\./root/\.(ssh|cargo|rustup|npm|cache|codegg|netrc|git-credentials|aws|docker|config/gh)
^\./home/agent/\.(ssh|cargo|rustup|npm|cache|codegg|netrc|git-credentials|aws|docker|config/gh)
^\./etc/(ssh|netrc|git-credentials)
^\./workspace/.+
^\./(hostshare|run|proc|sys|dev|tmp)/.+
^\./var/cache/apt/archives/.+\.deb$
^\./root/cargo-target
EOF
)
    if grep -E "$forbidden" "$listing" > "$LOGS/rootfs-forbidden.txt"; then
        cat "$LOGS/rootfs-forbidden.txt" >&2
        die "rootfs contains forbidden paths (see $LOGS/rootfs-forbidden.txt)"
    fi
    log "no forbidden paths in rootfs ($(wc -l < "$listing" | tr -d ' ') entries)"

    # Ownership and emptiness of the two agent directories.
    # Two listing formats reach this gate. GNU tar prints `uid/gid` as one field
    # after the mode; bsdtar prints a link count, then uid and gid, then size.
    # Normalise both to `uid/gid` before comparing.
    owner_awk='{ if ($2 ~ /\//) o=$2; else o=$3 "/" $4; if ($NF ~ re) v=o } END{print v}'
    tar -tvzf "$tar" ./home/agent/ ./workspace/ ./usr/local/bin/codegg ./usr/local/bin/codegg-sandbox-helper | tee "$LOGS/rootfs-owners.txt"
    [ "$(grep -cxE '^\./home/agent/?$' "$listing")" -eq 1 ] || die "duplicate /home/agent entries"
    [ "$(grep -cxE '^\./workspace/?$' "$listing")" -eq 1 ] || die "duplicate /workspace entries"
    [ "$(awk -v re='^\./home/agent/?$' "$owner_awk" "$LOGS/rootfs-owners.txt")" = "1000/1000" ] \
        || die "/home/agent is not owned by 1000/1000"
    [ "$(awk -v re='^\./workspace/?$' "$owner_awk" "$LOGS/rootfs-owners.txt")" = "1000/1000" ] \
        || die "/workspace is not owned by 1000/1000"
    [ "$(awk -v re='^\./usr/local/bin/codegg$' "$owner_awk" "$LOGS/rootfs-owners.txt")" = "0/0" ] \
        || die "codegg is not owned by root"
    if grep -qE '^\./home/agent/.+' "$listing"; then
        die "/home/agent is not empty in the rootfs"
    fi
    if grep -qE '^\./workspace/.+' "$listing"; then
        die "/workspace is not empty in the rootfs"
    fi
    log "rootfs content gate passed"
}

build_importer() {
    local cache="$WORK/swiftpm-cache"
    mkdir -p "$cache"
    # Seed SwiftPM's git cache from eggui-vm's resolved checkouts so resolution
    # does not re-clone the whole Containerization graph.
    if [ -d "$ROOT/../eggui-vm/.build/repositories" ] && [ ! -d "$cache/repositories" ]; then
        log "seeding SwiftPM cache from runtime/eggui-vm/.build"
        mkdir -p "$cache/repositories"
        rsync -a "$ROOT/../eggui-vm/.build/repositories/" "$cache/repositories/" || true
    fi
    log "building importer (SwiftPM; Containerization pinned by Package.resolved)"
    swift build --package-path "$ROOT/import" \
        --scratch-path "$WORK/swift-build" \
        --cache-path "$cache" \
        -c debug 2>&1 | tee "$LOGS/import-build.log"
    [ -x "$WORK/swift-build/debug/mkimage" ] || die "importer binary missing"
}

# --- dispatch ---------------------------------------------------------------

command=${1:-all}
case "$command" in
    -h|--help|help) usage ;;
esac
setup_dirs
take_lock

case "$command" in
    helper)  stage_helper ;;
    source)  stage_source ;;
    builder) stage_builder ;;
    rootfs)  stage_rootfs ;;
    import)  stage_import ;;
    verify)  stage_verify ;;
    cleanup) stage_cleanup ;;
    all)
        stage_helper
        stage_source
        stage_builder
        stage_rootfs
        stage_import
        stage_verify
        stage_cleanup
        ;;
    *) usage ;;
esac
