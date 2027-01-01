#!/usr/bin/env bash
# Exercise the workflow's actual script without network access or credentials.
set -euo pipefail
cd "$(dirname "$0")"
workflow=../workflows/coderabbit.yml
grep -Fq 'types: [labeled]' "$workflow"
grep -Fq "github.event.label.name == 'coderabbit-review'" "$workflow"
grep -Fq 'github.event.sender.id == 8681685' "$workflow"
grep -Fq 'github.event.sender.id == 376331455' "$workflow"
grep -Fq 'pull-requests: write' "$workflow"
! grep -Eq 'uses:|contents: write|issues: write' "$workflow" || exit 1
grep -Fq 'OWNER_TOKEN: ${{ secrets.REVIEWPAT }}' "$workflow"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
sed -n '/^        run: |$/,$p' "$workflow" | tail -n +2 | cut -c11- > "$tmp/run"
export OWNER_TOKEN="" GH_TOKEN=fake PR=67 HEAD_SHA=abc
export live='{"base":{"ref":"main"},"state":"open","draft":false,"head":{"sha":"abc"},"labels":[{"name":"coderabbit-review"}]}'
export comments='[]' tmp
gh() {
  case "$*" in
    "api user --jq .id") echo "${user_id:-8681685}" ;;
    "api repos/StavenCross/bdesk/pulls/67") echo "$live" ;;
    "api --paginate --slurp repos/StavenCross/bdesk/issues/67/comments?per_page=100")
      [[ "$comments" != fail ]] || return 1
      echo "[$comments]" ;;
    "api repos/StavenCross/bdesk/issues/67/comments -f body="*)
      printf '%s' "${4#body=}" >> "$tmp/post" ;;
    *) echo "Unexpected call $*" >&2; return 2 ;;
  esac
}
export -f gh
run() { rm -f "$tmp/post"; bash "$tmp/run"; }
run
grep -Fxq '@coderabbitai review' "$tmp/post"
body=$(cat "$tmp/post")
for change in '.base.ref="topic"' '.state="closed"' '.draft=true' '.head.sha="def"' '.labels=[]'; do
  live=$(jq "$change" <<< "$live") run
  test ! -f "$tmp/post"
done
prior() { jq -cn --arg body "$body" --arg login "$1" '[{user:{login:$login},body:$body}]'; }
comments=$(prior 'github-actions[bot]') run
test ! -f "$tmp/post"
comments=$(prior contributor) run
test -f "$tmp/post"
comments=$(prior 'github-actions[bot]') OWNER_TOKEN=fake run
test -f "$tmp/post"
body=$(cat "$tmp/post")
comments=$(prior StavenCross) OWNER_TOKEN=fake run
test ! -f "$tmp/post"
if user_id=1 OWNER_TOKEN=fake run; then exit 1; fi
test ! -f "$tmp/post"
if comments=fail run; then exit 1; fi
test ! -f "$tmp/post"
echo 'CodeRabbit contract passed'
