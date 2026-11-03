#!/bin/sh
set -eu

binary=${1:?usage: package-smoke.sh PATH_TO_EGGUI_BINARY}
binary=$(cd "$(dirname "$binary")" && pwd)/$(basename "$binary")
tmp=$(mktemp -d)
port=${EGGUI_SMOKE_PORT:-4189}
data="$tmp/data"
config="$tmp/config"
server_pid=

cleanup() {
  if [ -n "$server_pid" ]; then
    kill "$server_pid" 2>/dev/null || true
    wait "$server_pid" 2>/dev/null || true
  fi
  rm -rf "$tmp"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

"$binary" doctor --data-dir "$data" --config-dir "$config"
"$binary" serve --bind "127.0.0.1:$port" --data-dir "$data" --config-dir "$config" >"$tmp/server.log" 2>&1 &
server_pid=$!
ready=0
attempt=0
while [ "$attempt" -lt 60 ]; do
  if curl --silent --fail --max-time 2 "http://127.0.0.1:$port/api/v1/healthz" >"$tmp/health.json"; then
    ready=1
    break
  fi
  sleep 0.25
  attempt=$((attempt + 1))
done
if [ "$ready" -ne 1 ]; then
  cat "$tmp/server.log"
  exit 1
fi
html=$(curl --silent --fail --max-time 2 "http://127.0.0.1:$port/")
case "$html" in
  *"<html lang=\"en\">"*) ;;
  *) echo "the packaged binary did not serve its embedded UI" >&2; exit 1 ;;
esac
conversation=$(curl --silent --fail -X POST "http://127.0.0.1:$port/api/v1/conversations" \
  -H "Origin: http://127.0.0.1:$port" -H 'Content-Type: application/json' -d '{}')
conversation_id=$(printf '%s' "$conversation" | sed -n 's/.*"id":"\([^"]*\)".*/\1/p')
if [ -z "$conversation_id" ]; then
  echo "conversation creation returned no ID" >&2
  exit 1
fi
"$binary" backup "$tmp/roundtrip.tar.gz" --data-dir "$data"
kill "$server_pid"
wait "$server_pid"
server_pid=
"$binary" restore "$tmp/roundtrip.tar.gz" --data-dir "$data"
"$binary" doctor --data-dir "$data" --config-dir "$config"
"$binary" serve --bind "127.0.0.1:$port" --data-dir "$data" --config-dir "$config" >"$tmp/server-restored.log" 2>&1 &
server_pid=$!
ready=0
attempt=0
while [ "$attempt" -lt 60 ]; do
  if curl --silent --fail --max-time 2 "http://127.0.0.1:$port/api/v1/healthz" >/dev/null; then
    ready=1
    break
  fi
  sleep 0.25
  attempt=$((attempt + 1))
done
if [ "$ready" -ne 1 ]; then
  cat "$tmp/server-restored.log"
  exit 1
fi
curl --silent --fail "http://127.0.0.1:$port/api/v1/conversations/$conversation_id" >/dev/null
echo "Package smoke passed: embedded UI, health, chat persistence, backup, restore, restart."
