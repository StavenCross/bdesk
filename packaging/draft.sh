#!/usr/bin/env bash
# Only this local command may create an unpublished release. Never replace assets.
set -euo pipefail
umask 077
source_id=${1:?run ID or local}
input=${2:?candidate directory for local or notes file for hosted}
repo=StavenCross/bdesk
editions=(production diagnostics)
rev=$(git rev-parse HEAD)
version=$(cargo metadata --offline --locked --no-deps --format-version 1 | jq -er '.packages[0].version')
tag=v$version
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
out=$tmp/artifacts
mkdir "$out"
test -z "$(git status --porcelain)"
exec 9<"$(git rev-parse --git-common-dir)"
flock -n 9
if [[ $source_id == local ]]; then
    notes=${3:?notes}

else
    notes=$input
    [[ $source_id =~ ^[0-9]+$ ]]
    attempt=$(gh api "repos/$repo/actions/runs/$source_id" | jq -er --arg sha "$rev" \
        'select(.head_sha==$sha and .head_branch=="main" and .event=="workflow_dispatch"
         and .path==".github/workflows/candidates.yml" and .conclusion=="success") | .run_attempt')
    for edition in "${editions[@]}"; do
        gh run download "$source_id" -R "$repo" -n "bdesk-$edition-$attempt" -D "$out"
    done
fi
test -s "$notes"
title=$(head -1 "$notes")
[[ $title == "Bdesk $version · "?* ]]
tail -n +2 "$notes" > "$tmp/body"
test -s "$tmp/body"
diff <(grep "^## " "$tmp/body") <(grep "^## " docs/release.md | tail -7)
assets=()
for edition in "${editions[@]}"; do
    name=$(bash packaging/release.sh identity "$edition")
    if [[ $source_id == local ]]; then cp "$input/$name".{json,tar.gz,tar.gz.sha256} "$out/"; fi
    # Bind each digest to its own archive in the release notes template.
    hash=$(sha256sum "$out/$name.tar.gz" | cut -c1-64)
    awk -v name="$name.tar.gz" -v hash="$hash" '
        $0 == "**SHA-256** for `" name "`" { count++; pending=1; next }
        pending && NF { if ($0 != "`" hash "`") exit 1; pending=0 }
        END { if (pending || count != 1) exit 1 }
    ' "$tmp/body" || { echo "Missing or incorrect checksum in notes for $name.tar.gz" >&2; exit 1; }
    assets+=("$out/$name.tar.gz" "$out/$name.tar.gz.sha256")
done
sha256sum "${assets[@]}" > "$tmp/expected"
just verify-release "$out"
sha256sum -c "$tmp/expected"
test "$(gh api "repos/$repo/commits/main" --jq .sha)" = "$rev"
gh api --paginate "repos/$repo/releases" --jq '.[].tag_name' > "$tmp/tags"
gh api "repos/$repo/git/matching-refs/tags/$tag" --jq '.[].ref' >> "$tmp/tags"
if grep -Fx -e "$tag" -e "refs/tags/$tag" "$tmp/tags"; then exit 1; fi
gh release create "$tag" -R "$repo" --target "$rev" --draft --title "$title" --notes-file "$tmp/body" "${assets[@]}"
gh release view "$tag" -R "$repo" --json isDraft,targetCommitish,assets |
    jq -e --arg rev "$rev" --argjson count "${#assets[@]}" \
        '.isDraft and .targetCommitish==$rev and (.assets|length)==$count'
gh release download "$tag" -R "$repo" -D "$tmp/check"
for asset in "${assets[@]}"; do cmp "$asset" "$tmp/check/${asset##*/}"; done
echo 'Verified unpublished draft. Repeat digest and target checks before manual publication.'
