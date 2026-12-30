#!/usr/bin/env bash
# Check all upstream pins using a fresh directory, including any cached files.
set -euo pipefail
root=$(mktemp -d)
trap 'rm -rf -- "$root"' EXIT
bash packaging/inputs.sh "$root"
corrupt="$root/playwright/LICENSE"
printf 'wrong source' >"$corrupt"
if bash packaging/inputs.sh "$root"; then exit 1; fi
