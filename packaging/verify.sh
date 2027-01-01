#!/usr/bin/env bash
# Portable checks can reject a candidate. Only local desktop tests can qualify it.
set -euo pipefail
mode=${1:?mode}
out=$(realpath "${2:?candidate directory}")
case $mode in
    portable) editions=("${3:?edition}") ;;
    full) editions=(production diagnostics) ;;
    *) exit 2 ;;
esac
rev=$(git rev-parse HEAD)
version=$(cargo metadata --offline --locked --no-deps --format-version 1 | jq -er '.packages[0].version')
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
manifests=()
roots=()
# Both editions use the same dependencies. Reject accidental feature or graph drift.
for features in default packaged packaged,diagnostics; do
    flags=()
    if [[ $features != default ]]; then flags=(--no-default-features --features "$features"); fi
    cargo tree --offline --locked "${flags[@]}" --edges normal --prefix none --format '{p}' |
        awk '{print $1,$2}' | sort -u > "$work/$features"
    cargo tree --offline --locked "${flags[@]}" --depth 0 --format '{f}' > "$work/features"
    if [[ $features == packaged,diagnostics ]]; then
        grep -qx 'diagnostics,packaged' "$work/features"
    elif grep -q diagnostics "$work/features"; then exit 1; fi
done
diff "$work/packaged" "$work/packaged,diagnostics"
for edition in "${editions[@]}"; do
    name=$(bash packaging/release.sh identity "$edition")
    file=$name.tar.gz
    manifest="$out/$name.json"
    manifests+=("$name.json")
    archive=$(sha256sum "$out/$file" | cut -d' ' -f1)
    test "$(cat "$out/$file.sha256")" = "$archive  $file"
    jq -es --arg sha "$rev" --arg v "$version" --arg e "$edition" --arg a "$archive" \
        'length==1 and (.[0]|.revision==$sha and .version==$v and .edition==$e and .archive==$a)' "$manifest" >/dev/null
    root=$work/$name
    roots+=("$root")
    tar -tzf "$out/$file" | awk -F/ -v name="$name" '$1 != name || seen[$0]++ {exit 1}'
    tar -xzf "$out/$file" --no-same-owner -C "$work" -- "$name"
    test -s "$root/licenses/INDEX"
    awk '{print $1,"v"$2}' "$root/licenses/INDEX" | sort -u | diff - "$work/packaged"
    cut -c67- "$root/SHA256SUMS" > "$work/list"
    if grep -Eq '(^|/)(diagnostics/|[^/]*\.(log|jsonl)(\.|$))' "$work/list"; then exit 1; fi
    test -z "$(find "$root" ! -type d ! -type f -print -quit)"
    (cd "$root"; sha256sum --quiet --strict -c SHA256SUMS
     find . -type f ! -path ./SHA256SUMS -printf '%P\n' | LC_ALL=C sort > "$work/files"
     cut -c67- SHA256SUMS | diff - "$work/files")
    bin="$root/bin/bdesk"
    test "$(sha256sum "$bin" | cut -d' ' -f1)" = "$(jq -er .binary "$manifest")"
    mkdir -m700 "$work/home-$edition"
    sandbox=(env -i PATH=/usr/bin:/bin HOME="$work/home-$edition" XDG_RUNTIME_DIR="$work/home-$edition")
    marker='DEVELOPMENT ONLY — LOGGING AND LOCAL TELEMETRY ENABLED'
    install_args=()
    if [[ $edition == diagnostics ]]; then
        LC_ALL=C grep -aFq "$marker" "$bin"
        install_args=(--accept-local-diagnostics)
    else
        if LC_ALL=C grep -aEq "$marker|bdesk[.]jsonl|[0-9]bdesk11diagnostics" "$bin"; then exit 1; fi
    fi
    "${sandbox[@]}" "$bin" version | jq -e --arg rev "$rev" --arg v "$version" --arg e "$edition" \
        '.data | .edition==$e and .packaged==true and .revision==$rev and .version==$v' >/dev/null
    if [[ $mode == full ]]; then
        "${sandbox[@]}" bash tests/identity.sh "$bin"
        "${sandbox[@]}" bash tests/distribution.sh "$root" "${install_args[@]}"
    fi
    echo "$edition $rev $archive"
done
if [[ $mode == full ]]; then
    "${sandbox[@]}" bash tests/diagnostics.sh "${roots[@]}"
    test -t 0 || { echo 'Local acceptance requires a maintainer terminal.' >&2; exit 1; }
    echo 'Complete docs/candidates.md on these exact packages. Confirm all checks and review passed.'
    digest=$(cd "$out"; sha256sum "${manifests[@]}" | sha256sum | cut -d' ' -f1)
    read -r -p "Type PASS $digest to attest, or Enter to stop: " answer
    test "$answer" = "PASS $digest"
fi
