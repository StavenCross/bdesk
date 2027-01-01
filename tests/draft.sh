#!/usr/bin/env bash
# Dry run the write boundary using a throwaway repo and a local CLI double.
set -euo pipefail
export fixture
fixture=$(mktemp -d)
trap 'rm -rf "$fixture"' EXIT
mkdir "$fixture"/{repo,bin,input}
cp -R packaging docs "$fixture/repo/"
cd "$fixture/repo"
git init -q
git add .
git -c user.name=fixture -c user.email=test@example.invalid commit -qm baseline
export PATH="$fixture/bin:$PATH"
cat > "$fixture/bin/cargo" <<'SH'
#!/bin/bash
echo '{"packages":[{"version":"1.2.3"}]}'
SH
cat > "$fixture/bin/just" <<'SH'
#!/bin/bash
[[ $1 == verify-release && $scenario != failed && ! -e $2/bdesk-other.json ]]
SH
cat > "$fixture/bin/gh" <<'SH'
#!/bin/bash
set -eu
case "$*" in
    *actions/runs*) echo '{"head_sha":"wrong"}' ;;
    *commits/main*) git rev-parse HEAD ;;
    *matching-refs*) if [[ $scenario == tag ]]; then echo refs/tags/v1.2.3; fi ;;
    *releases*) if [[ $scenario == draft ]]; then echo v1.2.3; fi ;;
    'release create '*) [[ " $* " == *" --draft "* ]]; touch "$fixture/written" ;;
    'release view '*) echo "{\"isDraft\":true,\"targetCommitish\":\"$(git rev-parse HEAD)\",\"assets\":[1,2,3,4]}" ;;
    'release download '*) mkdir "${!#}"; cp "$fixture/input/"*.tar.gz* "${!#}/"
       if [[ $scenario == changed ]]; then echo bad >> "${!#}/bdesk-1.2.3-bazzite-x86_64.tar.gz"; fi ;;
    *) exit 2 ;;
esac
SH
chmod +x "$fixture/bin/"*
{ echo 'Bdesk 1.2.3 · Example'; grep '^## ' docs/release.md | tail -7; } > "$fixture/notes"
touch "$fixture/input/bdesk-1.2.3-bazzite-x86_64".{tar.gz,tar.gz.sha256,json} "$fixture/input/bdesk-other.json"
touch "$fixture/input/bdesk-1.2.3-DEVELOPMENT-LOGGING-bazzite-x86_64".{tar.gz,tar.gz.sha256,json}
export scenario=wrong
if bash packaging/draft.sh 1 "$fixture/notes"; then exit 1; fi
for scenario in failed draft tag changed valid; do
    rm -f "$fixture/written"
    if bash packaging/draft.sh local "$fixture/input" "$fixture/notes"; then
        test "$scenario" = valid
    else
        test "$scenario" != valid
    fi
    case $scenario in
        changed|valid) test -f "$fixture/written" ;;
        *) test ! -e "$fixture/written" ;;
    esac
done
