#!/usr/bin/env bash
# A fresh shell must be able to identify the CLI and connect over stdio.
set -euo pipefail
bin=${1:?pass path to bdesk}
"$bin" --help | grep '^bdesk health' >/dev/null
env -u HERMES_SESSION_ID -u CODEX_THREAD_ID -u CODEX_SESSION_ID BDESK_SESSION_ID=fixture "$bin" health | jq -e '.data.session=="available"'
printf '%s\n' '{"jsonrpc":"2.0","method":"initialize","id":1,"params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}' |
    "$bin" mcp --compact | jq -e '.result.serverInfo.name=="bdesk"'
# A launcher may inherit an empty generic ID from a parent shell.
env -u HERMES_SESSION_ID CODEX_THREAD_ID=managed BDESK_SESSION_ID='' "$bin" health | jq -e '.data.session=="available"'
env HERMES_SESSION_ID=managed BDESK_SESSION_ID='' "$bin" health | jq -e '.data.session=="available"'
