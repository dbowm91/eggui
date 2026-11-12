#!/usr/bin/env bash
# Assemble the coding image rootfs inside a VM booted from node:22-bookworm-slim.
#
# Runs as root, driven by `eggui-vm run` from ../build.sh, with the host share at
# /workspace and this script itself on the read-only /run/eggui-seed mount.
#
# Result: /workspace/out/final-rootfs.tar.gz — a numeric-owner gzipped tar of
# the complete rootfs, excluding every runtime mount and every cache/state dir.
set -euo pipefail

export DEBIAN_FRONTEND=noninteractive
export TZ=UTC

SHARE=/workspace
OUT=$SHARE/out
STAGE=/tmp/rootfs-export
RAW=/tmp/rootfs.tar
REPORT="$OUT/rootfs-report.txt"
mark() { printf '=== [%s] %s epoch=%s\n' "$1" "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$(date +%s)"; }
t0=$(date +%s)

mkdir -p "$OUT"
: > "$REPORT"
exec > >(tee -a "$REPORT") 2>&1

mark start
head -3 /etc/os-release
dpkg --print-architecture
uname -m
echo "setpriv=$(command -v setpriv || echo none) su=$(command -v su || echo none) tar=$(tar --version | head -1)"

# --- export mechanics self-test --------------------------------------------
# The helper mounts /workspace (virtiofs) and /home/agent (fresh ext4) and the
# guest has no CAP_SYS_ADMIN to unmount them. Their tar entries are therefore
# excluded and re-appended from a staging directory with the intended owner.
# Prove that exact tar invocation works before spending ten minutes on it.
T=$(mktemp -d)
mkdir -p "$T/root/etc" "$T/root/workspace" "$T/root/home/agent" \
         "$T/stage/workspace" "$T/stage/home/agent"
printf 'id=test\n' > "$T/root/etc/os-release"
printf 'x\n' > "$T/root/workspace/x"
printf 'y\n' > "$T/root/home/agent/y"
tar -cf "$T/a.tar" --format=posix --numeric-owner -C "$T/root" \
    --exclude='./workspace' --exclude='./home/agent' .
tar -rf "$T/a.tar" --format=posix --numeric-owner \
    -C "$T/stage" --transform 's,^,./,' home/agent workspace
LIST=$(tar -tf "$T/a.tar")
grep -qx './etc/os-release' <<<"$LIST"
grep -qE '^\./workspace/?$' <<<"$LIST"
grep -qE '^\./home/agent/?$' <<<"$LIST"
[ "$(grep -cxE '^\./workspace/?$' <<<"$LIST")" -eq 1 ]
[ "$(grep -cxE '^\./home/agent/?$' <<<"$LIST")" -eq 1 ]
if grep -qE '^\./(workspace/x|home/agent/y)$' <<<"$LIST"; then
    echo "FATAL: exclusion did not drop mount contents" >&2
    exit 1
fi
rm -rf "$T"
echo "export-mechanics-ok"

# --- packages ---------------------------------------------------------------
mark apt-start
apt-get update -qq
apt-get install -y -qq --no-install-recommends \
    python3 git curl ca-certificates build-essential ripgrep zip unzip procps \
    libssl3 libsqlite3-0
mark apt-done "($(( $(date +%s) - t0 ))s)"

echo "--- versions from base + apt ---"
node --version
npm --version
python3 --version
git --version
rg --version | head -1
gcc --version | head -1
make --version | head -1
curl --version | head -1
zip -v 2>/dev/null | head -1 || true
unzip -v 2>/dev/null | head -1 || true

# --- agent user at uid/gid 1000 ---------------------------------------------
# The node base image ships a `node` user at 1000:1000; the coding image
# reserves 1000 for `agent`.
if id -u node >/dev/null 2>&1; then userdel node 2>/dev/null || true; fi
if getent group node >/dev/null 2>&1; then groupdel node 2>/dev/null || true; fi
rm -rf /home/node
if id -u 1000 >/dev/null 2>&1; then
    echo "FATAL: uid 1000 is still in use by $(getent passwd 1000)" >&2
    exit 1
fi
groupadd -g 1000 agent
# -M: the home is created by the helper's mount at run time and by the rootfs
# export below. /workspace is the helper's virtiofs mount here, so it must not be
# chowned: the exported directory entries come from a staging tree with the
# intended 1000:1000 ownership.
useradd -u 1000 -g 1000 -d /home/agent -M -s /bin/bash agent
mkdir -p /home/agent /workspace
mark user-done

# --- CodeGG -----------------------------------------------------------------
install -m 0755 "$SHARE/out/codegg" /usr/local/bin/codegg
install -m 0755 "$SHARE/out/codegg-sandbox-helper" /usr/local/bin/codegg-sandbox-helper
mark codegg-installed

echo "--- identify ---"
id agent
getent passwd agent
getent group agent
ls -l /usr/local/bin/codegg /usr/local/bin/codegg-sandbox-helper
ls -ld /workspace /home/agent

# --- clear every cache and all root state -----------------------------------
apt-get clean
rm -rf /var/lib/apt/lists/* /var/cache/apt/archives/*.deb /var/cache/apt/*.bin \
       /var/log/apt /var/log/*.log /var/tmp/*
find /root -mindepth 1 -delete 2>/dev/null || true
find /home/agent -mindepth 1 -delete 2>/dev/null || true
find / -xdev -name '*.deb' -delete 2>/dev/null || true
find / -xdev -name '.bash_history' -delete 2>/dev/null || true
rm -rf /tmp/* 2>/dev/null || true
mark cache-cleared

# The image must not bake a host DNS resolver. Containerization already writes
# this neutral pair at boot; keep it explicit and independent of the host.
if ! awk '{print $5}' /proc/self/mountinfo | grep -qx /etc/resolv.conf; then
    printf 'nameserver 1.1.1.1\nnameserver 8.8.8.8\n' > /etc/resolv.conf
fi
printf '127.0.0.1 localhost\n::1 localhost ip6-localhost ip6-loopback\n' > /etc/hosts

echo "--- residual scan (both must be empty) ---"
echo "root_entries=$(find /root -mindepth 1 | wc -l | tr -d ' ')"
echo "home_agent_entries=$(find /home/agent -mindepth 1 | wc -l | tr -d ' ')"
ls -A /root || true
echo "--- space ---"
du -sh /usr /var /opt 2>/dev/null || true

# --- export -----------------------------------------------------------------
# /workspace and /home/agent are helper mounts: virtiofs and a fresh ext4 home
# whose root is owned 0:0 and contains lost+found. A guest without CAP_SYS_ADMIN
# cannot unmount them, so they are excluded from the traversal and appended
# afterwards from a staging directory with the intended ownership.
rm -rf "$STAGE" "$RAW"
install -d -m 0755 -o 1000 -g 1000 "$STAGE/home/agent" "$STAGE/workspace"
install -d -m 0755 -o 1000 -g 1000 "$STAGE/home"

cd /
mark tar-start
tar -cf "$RAW" --format=posix --numeric-owner --sort=name \
    --exclude='./proc/*' --exclude='./sys/*' --exclude='./dev/*' \
    --exclude='./run/*' --exclude='./tmp/*' \
    --exclude='./workspace' --exclude='./home/agent' \
    --exclude='./var/cache/apt/archives/*.deb' \
    .
tar -rf "$RAW" --format=posix --numeric-owner \
    -C "$STAGE" --transform 's,^,./,' home/agent workspace
mark tar-done "($(( $(date +%s) - t0 ))s)"

gzip -6 -c "$RAW" > "$OUT/final-rootfs.tar.gz"
rm -f "$RAW"
mark gzip-done "($(( $(date +%s) - t0 ))s)"

echo "--- archive ---"
ls -l "$OUT/final-rootfs.tar.gz"
sha256sum "$OUT/final-rootfs.tar.gz"
echo "archive_entries=$(tar -tzf "$OUT/final-rootfs.tar.gz" | wc -l | tr -d ' ')"
tar -tvzf "$OUT/final-rootfs.tar.gz" ./home/agent/ ./workspace/ ./usr/local/bin/codegg ./usr/local/bin/codegg-sandbox-helper
if tar -tzf "$OUT/final-rootfs.tar.gz" | grep -E '^\./workspace/.+|^\./home/agent/.+' ; then
    echo "FATAL: /workspace or /home/agent is not empty" >&2
    exit 1
fi

mark done "total=$(( $(date +%s) - t0 ))s"
