#!/usr/bin/env bash
# Build only from content-checked upstream sources and a fresh locked provider.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
sources=${BDESK_PLAYWRIGHT_SOURCE:-$HOME/.cache/bdesk-playwright/d4b2d94168e1ccf49a2e1105cef3f2fec7f342a0}
provider=$(realpath "$1")
out="$provider/extension"
test ! -e "$out"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"
while read -r hash path; do
    install -Dm644 "$sources/$path" "$path"
done < "$here/sources.sha256"
sha256sum --quiet -c "$here/sources.sha256"
(cd "$provider" && sha256sum --quiet -c "$here/provider.sha256")
cp "$here"/package{,-lock}.json .
npm ci --offline --ignore-scripts --no-audit --no-fund
es="$work/node_modules/.bin/esbuild"
cd baseline
git apply "$here/selection.patch"
mkdir -p "$out/lib"
cp -r icons ../LICENSE ../NOTICE "$out/"
printf '\nBdesk modifies target selection, discovery, provider routing and extension branding.\n' >>"$out/NOTICE"
for dep in react react-dom scheduler; do cp "../node_modules/$dep/LICENSE" "$out/LICENSE-$dep"; done
key=$(cat "$here/public.b64")
test "$(base64 -d "$here/public.b64"|sha256sum|cut -c1-32|tr '0-9a-f' 'a-p')" = "$(cat "$here/id")"
"$es" src/background.ts --bundle --format=esm --outfile="$out/lib/background.mjs" --log-level=warning
for page in connect manage; do
    "$es" "src/ui/$page.tsx" --bundle --format=esm --outfile="$out/lib/$page.js" --log-level=warning
    sed -e "s|$page.tsx|lib/$page.js|" -e 's|../../icons/|icons/|g' "src/ui/$page.html" >"$out/$page.html"
done
cat src/ui/{colors,icons,common,authToken}.css >"$out/common.css"
build=$(cat manifest.json "$out"/lib/* "$out"/*.html "$out"/common.css | sha256sum | cut -c1-12)
jq --arg key "$key" --arg build "bdesk-$build" '.version_name=$build | .key=$key | .name="Bdesk for Playwright" | .action.default_title=.name' manifest.json > "$out/manifest.json"
mkdir -p "$work/node_modules/playwright-core/lib"
file=node_modules/playwright-core/lib/coreBundle.js
cp "$provider/$file" "$work/$file"
cd "$work"
git apply "$here/provider.patch"
test "$(sha256sum "$file"|cut -c1-64)" = "$(cat "$here/patched.sha256")"
"$es" baseline/src/clientSession.ts --bundle --platform=node --log-level=warning --outfile="$work/session.cjs"
node "$here/target.test.cjs" "$work/session.cjs" "$work/$file"
cp "$file" "$provider/$file"
