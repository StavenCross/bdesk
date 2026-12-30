#!/usr/bin/env bash
# Fetch only the exact external files consumed by the stager. Existing files
# must pass the same checks. Keep signed RPM verification in stage.rs.
set -euo pipefail
root=${1:?pass a build cache directory}
mkdir -p "$root"/{rpms,playwright}
root=$(realpath "$root")
fetch() {
    test -f "$2" && return
    mkdir -p "$(dirname "$2")"
    curl --fail --silent --show-error --location --proto '=https' --retry 2 --max-time 90 "$1" -o "$2.part"
    mv "$2.part" "$2"
}
base=https://kojipkgs.fedoraproject.org/packages
for name in openbox openbox-libs imlib2; do
    src=openbox/3.6.1/32.fc45
    version=3.6.1-32.fc45
    if [[ $name == imlib2 ]]; then
        src=imlib2/1.12.5/4.fc45
        version=1.12.5-4.fc45
    fi
    file=$name-$version.x86_64.rpm
    fetch "$base/$src/data/signed/f577861e/x86_64/$file" "$root/rpms/$file"
    rpmkeys -K "$root/rpms/$file"
done
rev=d4b2d94168e1ccf49a2e1105cef3f2fec7f342a0
while read -r hash file; do
    fetch "https://raw.githubusercontent.com/microsoft/playwright/$rev/${file/#baseline\//packages/extension/}" "$root/playwright/$file"
    echo "$hash  $root/playwright/$file" | sha256sum --quiet -c -
done <extension/sources.sha256
