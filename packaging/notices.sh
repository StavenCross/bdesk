#!/usr/bin/env bash
# Collect normal Linux dependency notices from the locked source cache.
set -euo pipefail
out=${1:?destination}
mkdir -p "$out"
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
cargo tree --offline --locked --no-default-features --features "${2:-packaged}" --edges normal --prefix none --format '{p}' |
    awk '{print $1,$2}' |sort -u > "$tmp/names"
cargo metadata --offline --locked --no-default-features --features "${2:-packaged}" --format-version=1 --filter-platform x86_64-unknown-linux-gnu |
    jq -r '.packages[]|[.name, .version, .license, .manifest_path]|@tsv' >"$tmp/list"
while IFS=$'\t' read -r name ver license manifest; do
    grep -qxF "$name v$ver" "$tmp/names" || continue
    dir=$out/$name-$ver
    mkdir -p "$dir"
    printf '%s %s %s\n' "$name" "$ver" "$license" >> "$tmp/inventory"
    case $name in
        lyon_*) cp packaging/notices/lyon-MIT "$dir/LICENSE" ;;
        taffy) cp packaging/notices/taffy-MIT "$dir/LICENSE" ;;
        bdesk) cp LICENSE "$dir/" ;;
        *)
            src=$(dirname "$manifest")
            find "$src" -maxdepth 1 \( -iname 'licen*' -o -iname 'copying*' -o -iname 'notice*' -o -iname 'copyright*' \) -exec cp -r {} "$dir/" \;
            ;;
    esac
    test -n "$(find "$dir" -type f -print -quit)" || { echo "Missing notice for $name"; exit 1; }
done < "$tmp/list"
test "$(wc -l < "$tmp/names")" -eq "$(wc -l < "$tmp/inventory")"
sort "$tmp/inventory" >"$out/INDEX"
