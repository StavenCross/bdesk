#!/usr/bin/env bash
# Use an empty, disposable home. No existing desktop is stopped or changed.
set -euo pipefail
source_dir=$(realpath "${1:?pass the unpacked release}")
sandbox=$(mktemp -d)
trap 'rm -rf -- "$sandbox"' EXIT
export HOME="$sandbox" XDG_RUNTIME_DIR="$sandbox"
mkdir -p "$HOME/.local/bin"
bin="$HOME/.local/bin/bdesk"
test -x "$source_dir/bin/node"
test -x "$source_dir/native/usr/bin/Xvfb"
printf 'existing command' > "$bin"
if bash "$source_dir/install.sh"; then exit 1; fi
test "$(cat "$bin")" = 'existing command'
rm "$bin"
bash "$source_dir/install.sh"
bash "$source_dir/install.sh"
"$bin" version | jq -e '.data.packaged'
root="$HOME/.local/share/bdesk/current"
test -f "$HOME/.local/share/bdesk/extension/manifest.json"
test -f "$root/skills/bdesk/SKILL.md"
"$root/bin/node" -e 'console.log(process.version)'
"$bin" private check | jq -e '.status=="verified"'
mv "$root/bin/node" "$root/bin/missing-node"
"$bin" health | jq -e '.data.browser.missing | any(endswith("/bin/node"))'
if bash "$source_dir/install.sh"; then exit 1; fi
test ! -e "$root/bin/node"
