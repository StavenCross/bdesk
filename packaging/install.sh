#!/usr/bin/env bash
# Per-user offline installation. The user decides when an idle upgrade is safe.
set -euo pipefail
umask 077
fail() { printf 'Bdesk: %s\n' "$*" >&2; exit 1; }
(( EUID != 0 )) || fail "Run as your desktop user, without sudo."
[[ $(uname -sm) == 'Linux x86_64' ]] || fail "This build targets x86-64 Linux."
cd -P -- "$(dirname -- "$0")"
for tool in sha256sum jq flock diff; do command -v "$tool" >/dev/null || fail "Missing $tool"; done
sha256sum --quiet --strict -c SHA256SUMS || fail "Extract a fresh verified release."
version=$(bin/bdesk version | jq -er '.data | select(.packaged) | .version+"-"+.revision[0:12]')
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+-[0-9a-f]{12}$ ]] || fail "Invalid package identity."
edition=$(bin/bdesk version | jq -er .data.edition)
case "$edition" in
    diagnostics)
        echo 'DEVELOPMENT ONLY — LOGGING AND LOCAL TELEMETRY ENABLED' >&2
        echo 'Local files only in ~/.local/state/bdesk/diagnostics. No transmission. Up to 100 MiB, seven days during use.' >&2
        [[ $# == 1 && $1 == --accept-local-diagnostics ]] || fail "Review storage and run with --accept-local-diagnostics to select this edition."
        version+=-diagnostics ;;
    production) [[ $# == 0 ]] || fail "Unexpected production installer argument." ;;
    *) fail "Unknown edition." ;;
esac
bin/node --version >/dev/null
libraries=$(ldd native/usr/bin/Xvfb)
if grep -q 'not found' <<<"$libraries"; then
    grep 'not found' <<<"$libraries" >&2
    fail "Install the missing Xvfb libraries first."
fi
root="$HOME/.local/share/bdesk"
dest="$root/packages/$version"
link="$HOME/.local/bin/bdesk"
apps="$HOME/.local/share/applications"
icons="$HOME/.local/share/icons/hicolor/256x256/apps"
mkdir -p "$root/packages" "$HOME/.local/bin" "$apps" "$icons"
exec 9<"$root"
flock -n 9 || fail "Another installation is running."
[[ ! -e $root/current || -L $root/current ]] || fail "Existing current directory. Inspect it first."
check_link() {
    [[ -e $1 || -L $1 ]] || return 0
    local target suffix
    target=$(readlink "$1") || fail "Existing file at $1. Move it aside first."
    # Resolve home aliases, but never follow current into the old version.
    suffix=${2#"$root"}
    [[ $target == /* && $target == *"$suffix" && ${target%"$suffix"} -ef $root ]] ||
        fail "Existing link at $1 does not use this installation's current selector."
}
check_link "$link" "$root/current/bin/bdesk"
check_link "$apps/bdesk.desktop" "$root/current/bdesk.desktop"
check_link "$apps/bdesk-tray.desktop" "$root/current/bdesk-tray.desktop"
if [[ -e $root/extension || -L $root/extension ]]; then
    diff -qr provider/extension "$root/extension/" >/dev/null || fail "Extension differs. Back it up and follow the upgrade instructions."
fi
temp=$(mktemp -d "$root/.stage.XXXXXXXX")
trap 'rm -rf -- "$temp"' EXIT
if [[ -e $dest || -L $dest ]]; then
    [[ -d $dest && ! -L $dest ]] || fail "Unexpected package path."
    cmp SHA256SUMS "$dest/SHA256SUMS" || fail "Installed manifest differs."
    (cd "$dest" && sha256sum --quiet --strict -c SHA256SUMS) || fail "Installed files differ. Move the damaged package aside first."
else
    # Copy only the manifest and the files it covers. Ignore nearby downloads.
    mkdir "$temp/package"
    cp SHA256SUMS "$temp/package/"
    cut -c67- SHA256SUMS | tr '\n' '\0' | xargs -0 cp --parents -t "$temp/package" --
    (cd "$temp/package" && sha256sum --quiet --strict -c SHA256SUMS)
    mv -T "$temp/package" "$dest"
fi
# A client that cannot reach a socket cannot tell us a controller is idle.
# Query the login manager before replacing a previous installation.
if [[ -L $root/current && ! $root/current -ef $dest ]]; then
    for service in private personal; do
        state=$(systemctl --user show "bdesk-v2-$service.service" --property=ActiveState --value) ||
            fail "Cannot verify the login session. Run inside the desktop."
        [[ $state == inactive ]] || fail "Finish work and stop the $service controller before upgrading."
    done
fi
if [[ ! -e $root/extension ]]; then
    cp -RT "$dest/provider/extension" "$temp/extension"
    mv -T "$temp/extension" "$root/extension"
fi
if [[ ! -e $icons/bdesk.png && ! -L $icons/bdesk.png ]]; then cp icon-256.png "$icons/bdesk.png"; fi
for name in bdesk.desktop bdesk-tray.desktop; do
    [[ -L $apps/$name ]] || ln -sT "$root/current/$name" "$apps/$name"
done
[[ -L $link ]] || ln -sT "$root/current/bin/bdesk" "$link"
ln -sT "$dest" "$temp/current"
mv -Tf "$temp/current" "$root/current"
"$link" version
echo "Installed $link. Run bdesk health and follow the README for Chrome pairing."
