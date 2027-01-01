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
mkdir -p "$HOME/.local/share/bdesk"
printf 'preserve' > "$HOME/existing"
ln -s "$HOME/existing" "$HOME/.local/share/bdesk/install.lock"
printf 'existing command' > "$bin"
if bash "$source_dir/install.sh" "${@:2}"; then exit 1; fi
test "$(cat "$bin")" = 'existing command'
test "$(cat "$HOME/existing")" = preserve
rm "$bin"
bash "$source_dir/install.sh" "${@:2}"
bash "$source_dir/install.sh" "${@:2}"
"$bin" version | jq -e '.data.packaged'
root="$HOME/.local/share/bdesk/current"
test -f "$HOME/.local/share/bdesk/extension/manifest.json"
test -f "$root/skills/bdesk/SKILL.md"
for topic in desktop browser plans guides-and-maps recipes plugins; do
    test -s "$root/skills/bdesk/references/$topic.md"
done
"$root/bin/node" -e 'console.log(process.version)'
"$bin" private check | jq -e '.status=="verified"'
# Simulate the previous source install with no reachable service sockets.
mkdir -p "$HOME/previous/bin" "$HOME/tools"
ln -s "$source_dir/bin/bdesk" "$HOME/previous/bin/bdesk"
ln -sfnT "$HOME/previous" "$root"
cat > "$HOME/tools/systemctl" <<'STUB'
#!/bin/sh
case $FIXTURE in
    unknown) exit 1 ;;
    busy) echo active ;;
    idle) echo inactive ;;
esac
STUB
chmod +x "$HOME/tools/systemctl"
export PATH="$HOME/tools:$PATH"
for mode in unknown busy; do
    if FIXTURE=$mode bash "$source_dir/install.sh" "${@:2}"; then echo "unsafe upgrade $mode"; exit 1; fi
    test "$(readlink "$root")" = "$HOME/previous"
done
# A direct link would stay pinned after switching current.
ln -sfnT "$HOME/previous/bin/bdesk" "$bin"
if FIXTURE=idle bash "$source_dir/install.sh" "${@:2}"; then echo "accepted pinned link"; exit 1; fi
test "$(readlink "$root")" = "$HOME/previous"
ln -sfnT "$root/bin/bdesk" "$bin"
icon="$HOME/.local/share/icons/hicolor/256x256/apps/bdesk.png"
printf 'previous' > "$icon"
FIXTURE=idle bash "$source_dir/install.sh" "${@:2}"
test "$(cat "$icon")" = previous
test "$(readlink "$root")" != "$HOME/previous"
ln -s "$sandbox" "$sandbox/alias"
HOME="$sandbox/alias" FIXTURE=busy bash "$source_dir/install.sh" "${@:2}"
mv "$root/bin/node" "$root/bin/missing-node"
"$bin" health | jq -e '.data.browser.missing | any(endswith("/bin/node"))'
if bash "$source_dir/install.sh" "${@:2}"; then exit 1; fi
test ! -e "$root/bin/node"
