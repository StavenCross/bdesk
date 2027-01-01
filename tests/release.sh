#!/usr/bin/env bash
# Ensure manual CI stays read only and invalid inputs never reach GitHub.
set -euo pipefail
workflow=.github/workflows/candidates.yml
test -s "$workflow"
for file in packaging/{release,verify,draft,runner,hosted}.sh; do test -s "$file"; bash -n "$file"; done
grep -qx '  workflow_dispatch:' "$workflow"
grep -qx '  contents: read' "$workflow"
! grep -Eq 'push:|pull_request|schedule:|: write|secrets\.|gh release' "$workflow" || exit 1
test "$(grep -c 'uses:' "$workflow")" = "$(grep -Ec 'uses: actions/(checkout|upload-artifact)@[a-f0-9]{40}$' "$workflow")"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export PATH="$tmp:$PATH"
printf '#!/bin/bash\ntouch "%s/called"\nexit 1\n' "$tmp" > "$tmp/gh"
chmod +x "$tmp/gh"
for mode in portable full; do
    if bash packaging/verify.sh "$mode" "$tmp" production; then exit 1; fi
done
if bash packaging/draft.sh local "$tmp" /dev/null; then exit 1; fi
test ! -e "$tmp/called"
bash packaging/release.sh identity production
if bash packaging/release.sh identity unknown; then exit 1; fi
