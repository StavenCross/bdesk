#!/usr/bin/env bash
# Ensure checks stay read only and invalid inputs never reach GitHub.
set -euo pipefail
workflow=.github/workflows/candidates.yml
# PRs use a read-only merge checkout. Candidate preparation stays manual.
pr=.github/workflows/pr-checks.yml
grep -qx "          fetch-depth: 2" "$pr"
grep -q "python3 -B .github/ci/route.py" "$pr"
# A required check must always report and fail closed on any missing route.
! grep -Eq 'paths(-ignore)?:|continue-on-error:' "$pr" || exit 1
grep -A1 -Fx '      - run: bash packaging/hosted.sh check' "$pr" |
    grep -Fx "        if: steps.route.outputs.path != 'docs'" >/dev/null
test -s "$pr"
grep -qx '  pull_request:' "$pr"
grep -qx '  contents: read' "$pr"
grep -qx '    name: Bdesk PR checks' "$pr"
grep -qx '          persist-credentials: false' "$pr"
grep -Eq '^      - uses: actions/checkout@[a-f0-9]{40}$' "$pr"
! grep -Eq 'pull_request_target|: write|secrets\.|prepare|upload-artifact|^ +ref:' "$pr" || exit 1
test -s "$workflow"
# The default suite needs the font backend, a supported typeface and both host tools.
for package in fontconfig-devel dejavu-sans-fonts libsecret kwrite; do
    grep -Eq "^dnf install .* ${package}( |$)" packaging/hosted.sh
done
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
bash tests/draft.sh
# Even an internally consistent manifest cannot authorize an extra archive root.
name=$(bash packaging/release.sh identity production)
version=$(cargo metadata --locked --offline --no-deps --format-version 1 | jq -r '.packages[0].version')
rev=$(git rev-parse HEAD)
mkdir -p "$tmp/$name"/{bin,licenses}
cargo tree --locked --offline --features packaged --edges normal --prefix none --format '{p}' |
    awk '{sub(/^v/,"",$2);print $1,$2}' | sort -u > "$tmp/$name/licenses/INDEX"
printf '#!/bin/bash\necho %q\n' "{\"data\":{\"packaged\":true,\"version\":\"$version\",\"revision\":\"$rev\",\"edition\":\"production\"}}" > "$tmp/$name/bin/bdesk"
chmod +x "$tmp/$name/bin/bdesk"
(cd "$tmp/$name"; sha256sum bin/bdesk licenses/INDEX > SHA256SUMS)
candidate() {
    (cd "$tmp"; tar czf "$name.tar.gz" "$name" "$@"; sha256sum "$name.tar.gz" > "$name.tar.gz.sha256"
     jq -n --arg revision "$rev" --arg version "$version" --arg binary "$(sha256sum "$name/bin/bdesk"|cut -c1-64)" \
      --arg archive "$(cut -c1-64 "$name.tar.gz.sha256")" \
      '{revision:$revision,version:$version,edition:"production",binary:$binary,archive:$archive}' > "$name.json")
}
candidate
bash packaging/verify.sh portable "$tmp" production
touch "$tmp/extra"
candidate extra
if bash packaging/verify.sh portable "$tmp" production; then exit 1; fi
mkdir "$tmp/$name/diagnostics"
touch "$tmp/$name/diagnostics/fixture"
(cd "$tmp/$name"; sha256sum bin/bdesk diagnostics/fixture licenses/INDEX > SHA256SUMS)
candidate
if bash packaging/verify.sh portable "$tmp" production; then exit 1; fi
rm "$tmp/$name/diagnostics/fixture"
rmdir "$tmp/$name/diagnostics"
# Re-sign a contaminated candidate to exercise the binary scan independently.
printf '\n# bdesk.jsonl\n' >> "$tmp/$name/bin/bdesk"
(cd "$tmp/$name"; sha256sum bin/bdesk licenses/INDEX > SHA256SUMS)
candidate
if bash packaging/verify.sh portable "$tmp" production; then exit 1; fi
# Restore an uncontaminated binary, then change only its reported edition.
sed -i '/^# bdesk.jsonl/d;s/production/diagnostics/g' "$tmp/$name/bin/bdesk"
(cd "$tmp/$name"; sha256sum bin/bdesk licenses/INDEX > SHA256SUMS)
candidate
if bash packaging/verify.sh portable "$tmp" production; then exit 1; fi
