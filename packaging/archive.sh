#!/usr/bin/env bash
# Assemble a verified stage and its matching redistribution material.
set -euo pipefail
stage=$(realpath "${1:?staged package}")
out=$(realpath "${2:?existing output directory}")
(cd "$stage" && sha256sum --strict --quiet -c SHA256SUMS)
rev=$(git rev-parse HEAD)
id=$("$stage/bin/bdesk" version | jq -er --arg rev "$rev" '.data | select(.packaged and .revision==$rev) | .version')
[[ -z $(git status --porcelain) ]] || { echo 'Use a clean release checkout.'; exit 1; }
edition=$("$stage/bin/bdesk" version | jq -er .data.edition)
name=$(bash packaging/release.sh identity "$edition")
[[ $name == "bdesk-$id-"* ]]
features=packaged
if [[ $edition == diagnostics ]]; then features+=,diagnostics; fi
temp=$(mktemp -d)
trap 'rm -rf -- "$temp"' EXIT
dir=$temp/$name
mkdir -p "$dir/sources" "$dir/extension/upstream"
# Include only files actually covered by the staged manifest.
(cd "$stage"; cut -c67- SHA256SUMS | tr '\n' '\0' | xargs -0 cp --parents -t "$dir" --)
cp packaging/install.sh SECURITY.md "$dir/"
cp extension/upstream/{NOTICE,LICENSE} "$dir/extension/upstream/"
magick assets/bdesk.png -strip -resize 256x256 "$dir/icon-256.png"
bash packaging/notices.sh "$dir/licenses" "$features"
while read -r hash path; do
    file=$dir/sources/${path##*/}
    curl --proto '=https' --retry 2 -fsSL "https://kojipkgs.fedoraproject.org/packages/$path" -o "$file"
    echo "$hash  $file" | sha256sum --quiet -c -
done <<'SOURCES'
87b165dfe445730535d3d0259d6c49cd1739f1b6642d0ea301db5b1bc31f1cd5 openbox/3.6.1/32.fc45/src/openbox-3.6.1-32.fc45.src.rpm
7147595121bdf42f9963695a20040c502185540bd32d72c1b1b358ae91bbf2a2 imlib2/1.12.5/4.fc45/src/imlib2-1.12.5-4.fc45.src.rpm
11175d210946a2b07d9c08c8f1b4a759bf8d501a681487496da74245e0dd23ad xorg-x11-server/21.1.26/1.fc45/src/xorg-x11-server-21.1.26-1.fc45.src.rpm
SOURCES
# Keep package paths relative, ownership generic and all source notices intact.
(cd "$dir"; find . -type f -printf '%P\0' | LC_ALL=C sort -z | xargs -0 sha256sum > "$temp/sums"; mv "$temp/sums" SHA256SUMS)
tar --sort=name --owner=0 --group=0 --numeric-owner -C "$temp" -czf "$out/$name.tar.gz" "$name"
(cd "$out"; sha256sum "$name.tar.gz" > "$name.tar.gz.sha256")
