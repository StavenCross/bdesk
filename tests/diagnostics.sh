#!/usr/bin/env bash
# Exercise installed diagnostics only in a disposable local home.
set -euo pipefail
prod=$(realpath "$1")
dev=$(realpath "$2")
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export HOME=$tmp XDG_RUNTIME_DIR=$tmp PATH=/usr/bin:/bin BDESK_DIAGNOSTICS=1
log=$HOME/.local/state/bdesk/diagnostics/bdesk.jsonl
bin=$HOME/.local/bin/bdesk
if bash "$dev/install.sh"; then exit 1; fi
bash "$prod/install.sh"
"$bin" health >/dev/null
test ! -e "$log"
mkdir "$tmp/tools"
printf '#!/bin/bash\necho inactive\n' > "$tmp/tools/systemctl"
chmod +x "$tmp/tools/systemctl"
export PATH=$tmp/tools:$PATH
bash "$dev/install.sh" --accept-local-diagnostics
"$bin" health | jq -e '.data.edition=="diagnostics"'
(
    exec 8<"$HOME/.local/share/bdesk"
    flock -x 8
    previous=$(sha256sum "$log")
    "$bin" health | jq -e '.data.collection=="degraded"'
    test "$(sha256sum "$log")" = "$previous"
)
if "$bin" 'synthetic-private-marker' >/dev/null; then exit 1; fi
bash tests/identity.sh "$bin"
printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"initialize"}' \
    '{"jsonrpc":"2.0","method":"notifications/initialized"}' \
    '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"private_desktop","arguments":{"action":"status"}}}' |
    "$bin" mcp --compact | jq -es 'any(.[];.id==2 and has("result"))'
jq -es 'any(.[];.source=="mcp" and .operation=="status" and .desktop=="private")' "$log"
jq -es 'any(.[];.kind=="operation") and any(.[];.kind=="error") and any(.[];.source=="mcp")' "$log"
if grep -F synthetic-private-marker "$log"; then exit 1; fi
# One real controller with a disposable runtime, never a live checkout.
"$bin" private serve >/dev/null &
controller=$!
trap 'kill "$controller" 2>/dev/null || true; rm -rf "$tmp"' EXIT
for _ in {1..100}; do
    if "$bin" private status >/dev/null; then break; fi
    sleep .05
done
"$bin" private status >/dev/null
export BDESK_SESSION_ID=fixture
refusal=$("$prod/bin/bdesk" private observe || true)
jq -e '.code=="service_revision_mismatch"' <<< "$refusal"
for _ in {1..5}; do
    "$bin" private observe >/dev/null || true
    sleep .05
done
jq -es 'group_by(.trace) | any(.[]; any(.[];.source=="controller") and any(.[];.source=="cli"))' "$log"
kill "$controller"
wait "$controller" || true
trap 'rm -rf "$tmp"' EXIT
# A client that survived a selection change must stop recording.
coproc OLD { "$bin" mcp --compact; }
echo '{"jsonrpc":"2.0","id":1,"method":"initialize"}' >&"${OLD[1]}"
read -r -t 5 reply <&"${OLD[0]}"
jq -e '.result.serverInfo.edition=="diagnostics"' <<< "$reply"
before=$(sha256sum "$log")
bash "$prod/install.sh"
"$bin" health | jq -e '.data.edition=="production"'
echo '{"jsonrpc":"2.0","id":2,"method":"ping"}' >&"${OLD[1]}"
read -r -t 5 reply <&"${OLD[0]}"
jq -e '.id==2' <<< "$reply"
echo '{"jsonrpc":"2.0","method":"notifications/initialized"}' >&"${OLD[1]}"
echo '{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"private_checkout","arguments":{}}}' >&"${OLD[1]}"
read -r -t 5 reply <&"${OLD[0]}"
jq -e '.error.message=="Restart Bdesk after changing packages"' <<< "$reply"
test "$(sha256sum "$log")" = "$before"
