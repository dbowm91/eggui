#!/usr/bin/env bash
# Prove the produced coding image inside a VM booted from it.
#
# Runs as root, driven by `eggui-vm run` from ../build.sh with:
#   * --network none            (no registry, no provider, no DNS)
#   * --seed-dir <dir>          (this script, read-only at /run/eggui-seed)
#   * --workspace <empty dir>   (so an empty /workspace means an empty mount)
#
# Every check is recorded; the script exits non-zero if any of them fail and
# only then prints VERIFY-DONE, which build.sh requires.
set -uo pipefail

FAIL=0
ok()  { printf 'PASS  %s\n' "$*"; }
bad() { printf 'FAIL  %s\n' "$*"; FAIL=1; }
have() { command -v "$1" >/dev/null 2>&1; }

echo "=== boot identity ==="
id
uname -a
head -2 /etc/os-release
echo "mounts:"
awk '{print $5}' /proc/self/mountinfo | grep -E ' /(workspace|home/agent)$' || true

echo "=== required binaries ==="
for bin in codegg codegg-sandbox-helper node python3 git rg; do
    if have "$bin"; then ok "$bin present at $(command -v "$bin")"; else bad "$bin missing"; fi
done
[ -x /usr/local/bin/codegg ] && ok "codegg mode is executable" || bad "codegg not executable"
[ -x /usr/local/bin/codegg-sandbox-helper ] && ok "sandbox helper executable" || bad "sandbox helper not executable"
ls -l /usr/local/bin/codegg /usr/local/bin/codegg-sandbox-helper

echo "=== versions ==="
CODEGG_VERSION=$(codegg --version 2>&1) && ok "codegg --version: $CODEGG_VERSION" || bad "codegg --version failed"
node --version   && ok "node --version"   || bad "node --version failed"
npm --version    && ok "npm --version"    || bad "npm --version failed"
python3 --version && ok "python3 --version" || bad "python3 --version failed"
git --version    && ok "git --version"    || bad "git --version failed"
RG_VERSION=$(rg --version 2>/dev/null | head -1)
[ -n "$RG_VERSION" ] && ok "rg --version: $RG_VERSION" || bad "rg --version failed"
# Version probes go through a command substitution: a bare `tool --version |
# head -1` trips `pipefail` when head closes the pipe (SIGPIPE) and would report
# a present tool as missing.
GCC_VERSION=$(gcc --version 2>/dev/null | head -1)
[ -n "$GCC_VERSION" ] && ok "gcc present: $GCC_VERSION" || bad "gcc missing"
MAKE_VERSION=$(make --version 2>/dev/null | head -1)
[ -n "$MAKE_VERSION" ] && ok "make present: $MAKE_VERSION" || bad "make missing"
ZIP_VERSION=$(zip -v 2>/dev/null | grep -m1 -i "info-zip")
[ -n "$ZIP_VERSION" ] && ok "zip present: $ZIP_VERSION" || bad "zip missing"
UNZIP_VERSION=$(unzip -v 2>/dev/null | grep -m1 -E "^UnZip")
[ -n "$UNZIP_VERSION" ] && ok "unzip present" || bad "unzip missing"

echo "=== dynamic linkage (no 'not found') ==="
if ldd /usr/local/bin/codegg | grep -q 'not found'; then bad "codegg has unresolved libraries"; else ok "codegg shared libraries resolve"; fi
ldd /usr/local/bin/codegg-sandbox-helper | grep -q 'not found' \
    && bad "sandbox helper has unresolved libraries" || ok "sandbox helper shared libraries resolve"
ldd /usr/local/bin/codegg | sed -n '1,8p'

echo "=== agent user and directories ==="
id agent
getent passwd agent
getent group agent
AGENT_UID=$(id -u agent 2>/dev/null)
AGENT_GID=$(id -g agent 2>/dev/null)
[ "$AGENT_UID" = "1000" ] && ok "agent uid is 1000" || bad "agent uid is '${AGENT_UID:-none}'"
[ "$AGENT_GID" = "1000" ] && ok "agent gid is 1000" || bad "agent gid is '${AGENT_GID:-none}'"
ls -ld /home/agent /workspace
[ -d /home/agent ] && ok "/home/agent exists" || bad "/home/agent missing"
[ -d /workspace ] && ok "/workspace exists" || bad "/workspace missing"
WS_ENTRIES=$(find /workspace -mindepth 1 | wc -l | tr -d ' ')
[ "$WS_ENTRIES" = "0" ] && ok "/workspace is empty" || bad "/workspace has $WS_ENTRIES entries"
echo "home_agent_entries_host_mount=$(find /home/agent -mindepth 1 | wc -l | tr -d ' ') (helper-mounted fresh home; image copy was gated at tar time)"

echo "=== credential / cache / state scan ==="
for path in \
    /root/.ssh /home/agent/.ssh \
    /root/.cargo /home/agent/.cargo \
    /root/.rustup /home/agent/.rustup \
    /root/.codegg /home/agent/.codegg \
    /root/.npm /home/agent/.npm \
    /root/.cache /home/agent/.cache \
    /root/.netrc /home/agent/.netrc \
    /root/.git-credentials /home/agent/.git-credentials \
    /root/.aws /home/agent/.aws \
    /root/.docker/config.json /home/agent/.docker/config.json \
    /home/agent/.config/gh/hosts.yml \
    /root/cargo-target; do
    if [ -e "$path" ]; then bad "unexpected $path"; else ok "absent $path"; fi
done
echo "root_entries=$(find /root -mindepth 1 | wc -l | tr -d ' ')"
ls -A /root || true
if grep -rIl -m1 -E 'BEGIN (OPENSSH|RSA|EC|DSA|PRIVATE) PRIVATE KEY|sk-[A-Za-z0-9]{32,}|ghp_[A-Za-z0-9]{36}|AKIA[0-9A-Z]{16}' \
        /root /home/agent /etc 2>/dev/null; then
    bad "credential-shaped content found under /root, /home/agent or /etc"
else
    ok "no credential-shaped content under /root, /home/agent or /etc"
fi
if grep -rIl -m1 '/Users/davidbowman' /root /home/agent /etc /usr/local/bin 2>/dev/null; then
    bad "host path leaked into the image"
else
    ok "no host build path under /root, /home/agent, /etc, /usr/local/bin"
fi

echo "=== no relay ==="
if [ -e /usr/local/bin/eggui-gateway-shim ] || [ -e /run/eggui-seed/gateway.json ]; then
    bad "the gateway relay or its config is present in the image"
else
    ok "no gateway relay and no gateway config in the image"
fi

echo "=== package set (dpkg) ==="
dpkg -l 2>/dev/null | awk '/^ii/ && ($2 ~ /^(build-essential|python3|git|curl|ca-certificates|ripgrep|zip|unzip)$/) {print $2, $3}'
echo "node_source=$(command -v node) npm_source=$(command -v npm)"

echo "=== host initialize: plain pipes, no PTY, no provider, no network ==="
# Empty HOME: no config file, no credential, no provider. `setpriv` drops to the
# image's agent user; there is no terminal and no tty allocation anywhere.
INIT='{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"clientName":"eggui-coding-image"}}'
RESP=/tmp/host-initialize.jsonl
ERR=/tmp/host-stderr.txt
rm -f "$RESP" "$ERR"
# /home/agent here is the helper's fresh home image; make it writable by the
# user under test. If it cannot be made writable, fall back to a clean empty
# directory under /tmp — the point of the check is the handshake with no
# provider, not the home path.
HOME_FOR_HOST=/home/agent
chown 1000:1000 /home/agent 2>/dev/null || true
if ! setpriv --reuid 1000 --regid 1000 --clear-groups test -w /home/agent 2>/dev/null; then
    mkdir -p /tmp/agent-home
    chown 1000:1000 /tmp/agent-home
    HOME_FOR_HOST=/tmp/agent-home
fi
echo "host_home=$HOME_FOR_HOST"
if command -v setpriv >/dev/null 2>&1; then
    printf '%s\n' "$INIT" | setpriv --reuid 1000 --regid 1000 --clear-groups \
        env -i HOME="$HOME_FOR_HOST" PATH=/usr/local/bin:/usr/bin:/bin \
        /usr/local/bin/codegg host --stdio > "$RESP" 2> "$ERR"
    HOST_STATUS=$?
else
    printf '%s\n' "$INIT" | su -s /bin/sh agent -c \
        "cd / && HOME=$HOME_FOR_HOST PATH=/usr/local/bin:/usr/bin:/bin /usr/local/bin/codegg host --stdio" \
        > "$RESP" 2> "$ERR"
    HOST_STATUS=$?
fi
echo "host_exit=$HOST_STATUS"
echo "host_stdout_lines=$(wc -l < "$RESP" | tr -d ' ')"
cat "$RESP"
echo "--- host stderr ---"
cat "$ERR"

if python3 - "$RESP" <<PY
import json, sys
path = sys.argv[1]
with open(path) as fh:
    lines = [line for line in fh if line.strip()]
if not lines:
    print("no response line")
    sys.exit(1)
response = None
for line in lines:
    message = json.loads(line)
    if message.get("id") == 1:
        response = message
if response is None:
    print("no response for id 1")
    sys.exit(1)
result = response.get("result", {})
assert result.get("apiVersion") == 1, f"apiVersion={result.get('apiVersion')!r}"
caps = result.get("capabilities") or []
assert "descriptor" in caps, f"capabilities={caps!r}"
assert result.get("codeggVersion"), f"codeggVersion={result.get('codeggVersion')!r}"
print("HOST_INITIALIZE_OK apiVersion=1 capabilities=" + ",".join(caps))
print(json.dumps(response, indent=2, sort_keys=True))
PY
then
    ok "host initialize returned apiVersion 1, the descriptor capability and a version"
else
    bad "host initialize response did not match"
fi

if [ "$FAIL" -ne 0 ]; then
    echo "VERIFY-FAILED"
    exit 1
fi
echo "VERIFY-DONE"
