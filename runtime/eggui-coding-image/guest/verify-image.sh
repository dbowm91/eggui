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

echo "=== tool round-trip: one bash call, offline, no credential ==="
# `initialize` alone cannot see whether the session's tool registry is rooted in
# the workspace, and that is a real failure mode: a host built without a
# per-session root answers the handshake and then every workspace tool refuses
# the call, so the agent produces nothing while the protocol looks healthy.
#
# A local stub plays the provider. It answers the first request with one `bash`
# tool call, records the tool result that comes back in the second request, and
# answers with plain text. The stub is the only endpoint: loopback, no key, no
# network.
STUB=/tmp/tool-stub.py
DRIVER=/tmp/tool-driver.py
PROOF=/tmp/tool-proof.json
TURN=/tmp/tool-turn.jsonl
TURN_ERR=/tmp/tool-turn.err
rm -f "$PROOF" "$TURN" "$TURN_ERR"
cat > "$STUB" <<'STUB_PY'
import fcntl
import json
import os
import socket
import struct
from http.server import BaseHTTPRequestHandler, HTTPServer


def bring_up_loopback():
    """`--network none` leaves lo down on some boots; the stub needs it up."""
    sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    try:
        request = struct.pack("16sh", b"lo", 0)
        flags = struct.unpack("16sh", fcntl.ioctl(sock.fileno(), 0x8913, request))[1]
        if not flags & 1:
            fcntl.ioctl(sock.fileno(), 0x8914, struct.pack("16sh", b"lo", flags | 1))
    finally:
        sock.close()


bring_up_loopback()

PROOF = "/tmp/tool-proof.json"
MARKER = "eggui-tool-roundtrip-ok"


def record(**fields):
    data = {}
    if os.path.exists(PROOF):
        try:
            with open(PROOF) as handle:
                data = json.load(handle)
        except (OSError, ValueError):
            data = {}
    data.update(fields)
    with open(PROOF, "w") as handle:
        json.dump(data, handle)


def sse(handler, chunks):
    body = "".join("data: %s\n\n" % json.dumps(chunk) for chunk in chunks)
    body += "data: [DONE]\n\n"
    raw = body.encode()
    handler.send_response(200)
    handler.send_header("Content-Type", "text/event-stream")
    handler.send_header("Content-Length", str(len(raw)))
    handler.end_headers()
    handler.wfile.write(raw)


def chunk(delta, finish=None):
    return {
        "id": "stub",
        "object": "chat.completion.chunk",
        "choices": [{"index": 0, "finish_reason": finish, "delta": delta}],
    }


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        length = int(self.headers.get("content-length") or 0)
        try:
            body = json.loads(self.rfile.read(length) or b"{}")
        except ValueError:
            body = {}
        tools = []
        for tool in body.get("tools") or []:
            function = tool.get("function") or {}
            if function.get("name"):
                tools.append((function["name"], function.get("parameters") or {}))
        tool_messages = [m for m in body.get("messages") or [] if m.get("role") == "tool"]
        if not tool_messages:
            if not tools:
                # Some requests carry no tools at all (a title or preamble call).
                # They are not the turn under test, so they neither record nor
                # consume the stub's single tool-call answer.
                sse(self, [chunk({"role": "assistant"}), chunk({"content": "ok"}, "stop")])
                return
            record(tools=[name for name, _ in tools])
            chosen = next(((n, p) for n, p in tools if n == "bash"), None)
            if chosen is None:
                chosen = next(((n, p) for n, p in tools if "bash" in n.lower()), None)
            if chosen is None:
                record(no_bash_offered=[name for name, _ in tools])
                sse(self, [chunk({"role": "assistant"}), chunk({"content": "no tool"}, "stop")])
                return
            name, parameters = chosen
            properties = (parameters or {}).get("properties") or {}
            argument = "command"
            for candidate in ("command", "cmd", "script", "input"):
                if candidate in properties:
                    argument = candidate
                    break
            record(tool=name, argument=argument)
            payload = json.dumps({argument: "printf " + MARKER})
            sse(
                self,
                [
                    chunk({"role": "assistant"}),
                    chunk(
                        {
                            "tool_calls": [
                                {
                                    "index": 0,
                                    "id": "call_stub_1",
                                    "type": "function",
                                    "function": {"name": name, "arguments": payload},
                                }
                            ]
                        }
                    ),
                    chunk({}, "tool_calls"),
                ],
            )
            return
        content = "\n".join(str(message.get("content")) for message in tool_messages)
        record(tool_results=content[:4000], marker=MARKER in content, tool_calls=len(tool_messages))
        sse(self, [chunk({"role": "assistant"}), chunk({"content": "done"}), chunk({}, "stop")])


HTTPServer(("127.0.0.1", 8765), Handler).serve_forever()
STUB_PY

cat > "$DRIVER" <<'DRIVER_PY'
import json
import subprocess
import sys

process = subprocess.Popen(
    ["/usr/local/bin/codegg", "host", "--stdio"],
    stdin=subprocess.PIPE,
    stdout=subprocess.PIPE,
    stderr=subprocess.PIPE,
)


def send(frame):
    process.stdin.write((json.dumps(frame) + "\n").encode())
    process.stdin.flush()


def read():
    line = process.stdout.readline()
    if not line:
        raise SystemExit("the host closed stdout")
    frame = json.loads(line)
    print(json.dumps(frame))
    return frame


def read_response(identifier):
    while True:
        frame = read()
        if frame.get("id") == identifier:
            return frame


send({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"clientName": "eggui-tool-roundtrip"}})
read_response(1)
descriptor = {
    "id": "verify",
    "displayName": "Verify",
    "baseUrl": "http://127.0.0.1:8765/v1",
    "protocol": "chat_completions",
    "headers": [],
    "credential": {"kind": "api_key", "value": "verify-not-a-key"},
    "models": [
        {
            "id": "verify-model",
            "contextWindow": 32000,
            "maxOutputTokens": 4096,
            "supportsTools": True,
        }
    ],
}
send(
    {
        "jsonrpc": "2.0",
        "id": 2,
        "method": "session/open",
        "params": {
            "workspace": "/workspace",
            "model": "verify-model",
            "agent": "build",
            "approval": "yolo",
            "sandbox": "workspace-write",
            "sessionId": "verify-session",
            "provider": descriptor,
        },
    }
)
opened = read_response(2)
if "error" in opened:
    raise SystemExit("session/open failed: " + json.dumps(opened))
send(
    {
        "jsonrpc": "2.0",
        "id": 3,
        "method": "turn/submit",
        "params": {
            "sessionId": "verify-session",
            "turnId": "v1",
            "prompt": "Run the bash tool once with the command you were given, then report its output.",
        },
    }
)
read_response(3)
while True:
    frame = read()
    if frame.get("method") == "turn/done":
        break
    if frame.get("method") == "turn/error":
        raise SystemExit("turn/error: " + json.dumps(frame))
send({"jsonrpc": "2.0", "id": 4, "method": "session/close", "params": {"sessionId": "verify-session"}})
read_response(4)
process.stdin.close()
process.wait(timeout=60)
sys.stderr.write(process.stderr.read().decode("utf-8", "replace")[-4000:])
DRIVER_PY

python3 "$STUB" &
STUB_PID=$!
for _ in $(seq 1 50); do
    if python3 - <<'READY'
import socket
sock = socket.socket()
sock.settimeout(0.2)
try:
    sock.connect(("127.0.0.1", 8765))
    raise SystemExit(0)
except OSError:
    raise SystemExit(1)
finally:
    sock.close()
READY
    then break; fi
    sleep 0.2
done
echo "stub_pid=$STUB_PID"
if command -v setpriv >/dev/null 2>&1; then
    timeout 180 setpriv --reuid 1000 --regid 1000 --clear-groups \
        env -i HOME="$HOME_FOR_HOST" PATH=/usr/local/bin:/usr/bin:/bin \
        python3 "$DRIVER" > "$TURN" 2> "$TURN_ERR"
    TURN_STATUS=$?
else
    timeout 180 su -s /bin/sh agent -c \
        "HOME=$HOME_FOR_HOST PATH=/usr/local/bin:/usr/bin:/bin python3 $DRIVER" > "$TURN" 2> "$TURN_ERR"
    TURN_STATUS=$?
fi
kill "$STUB_PID" 2>/dev/null || true
wait "$STUB_PID" 2>/dev/null || true
echo "tool_turn_exit=$TURN_STATUS"
tail -6 "$TURN" || true
echo "--- tool turn stderr ---"
cat "$TURN_ERR" || true
echo "--- tool proof ---"
cat "$PROOF" || true

if [ "$TURN_STATUS" -eq 0 ] && python3 - "$PROOF" <<'CHECK_PY'
import json
import sys

with open(sys.argv[1]) as handle:
    proof = json.load(handle)
tools = proof.get("tools") or []
assert tools, "the host offered no tool definitions"
assert proof.get("tool"), f"no tool call was placed: {proof}"
assert proof.get("marker") is True, f"the tool result did not carry the marker: {proof.get('tool_results')!r}"
print("TOOL_ROUNDTRIP_OK tool=%s argument=%s tools=%s" % (proof["tool"], proof.get("argument"), ",".join(tools)))
CHECK_PY
then
    ok "one bash tool call ran inside the image and its stdout came back"
else
    bad "the tool round-trip failed (see /tmp/tool-proof.json and /tmp/tool-turn.err)"
fi

if [ "$FAIL" -ne 0 ]; then
    echo "VERIFY-FAILED"
    exit 1
fi
echo "VERIFY-DONE"
