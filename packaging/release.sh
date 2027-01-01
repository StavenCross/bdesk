#!/usr/bin/env bash
# Shared package identity and clean staging for hosted and local builds.
set -euo pipefail
cache=${BDESK_INPUTS:-$HOME/.cache/bdesk-inputs}
export BDESK_PLAYWRIGHT_SOURCE="$cache/playwright"
revision=$(git rev-parse HEAD)
version=$(cargo metadata --locked --offline --no-deps --format-version 1 | jq -er '.packages[0].version')
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
if [[ $1 == extension ]]; then
    cp provider/package{,-lock}.json "$work/"
    (cd "$work"; npm ci --offline --ignore-scripts --no-fund --no-audit)
    bash extension/build.sh "$work"
    exit
fi
case ${2:?edition} in
    production) name=bdesk-$version-bazzite-x86_64; features=packaged; suffix= ;;
    diagnostics) name=bdesk-$version-DEVELOPMENT-LOGGING-bazzite-x86_64; features=packaged,diagnostics; suffix=-diagnostics ;;
    *) exit 2 ;;
esac
if [[ $1 == identity ]]; then echo "$name"; exit; fi
test "$1" = package
test -z "$(git status --porcelain)"
out=$(realpath "${3:?output directory}")
test -d "$out" && test ! -e "$out/$name.tar.gz" || exit 1
export BDESK_REVISION="$revision"
export RUSTFLAGS
RUSTFLAGS="--remap-path-prefix=$PWD=/src --remap-path-prefix=$HOME=/build --remap-path-prefix=$(realpath "$HOME")=/build"
unset CARGO_TARGET_DIR
cargo build --release --locked --offline --no-default-features --features "$features"
binary=$(sha256sum target/release/bdesk | cut -d' ' -f1)
cargo run --release --example stage --no-default-features --features "$features" --offline --locked -- "$cache/rpms" "$work"
bash packaging/archive.sh "$work/$version-${revision:0:12}$suffix" "$work"
archive=$(sha256sum "$work/$name.tar.gz" | cut -d' ' -f1)
jq -n --arg revision "$revision" --arg version "$version" --arg edition "$2" \
    --arg binary "$binary" --arg archive "$archive" \
    '{revision:$revision,version:$version,edition:$edition,binary:$binary,archive:$archive}' > "$work/$name.json"
bash packaging/verify.sh portable "$work" "$2"
mv "$work/$name".{json,tar.gz,tar.gz.sha256} "$out/"
