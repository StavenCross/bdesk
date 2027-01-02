#!/usr/bin/env bash
# Exercise PR dispatch without building the application or preparing a candidate.
set -euo pipefail
pr=.github/workflows/pr-checks.yml
grep -Fxq '        suite: [default, packaged, diagnostics]' "$pr"
grep -Fxq '      fail-fast: false' "$pr"
grep -Fxq "    if: needs.route.outputs.path != 'docs'" "$pr"
grep -Fxq '    needs: [route, suites]' "$pr"
grep -Fxq '    if: always()' "$pr"
grep -Fq "bash packaging/hosted.sh check \"\$SUITE\"" "$pr"
# Execute the actual required-check predicate, including skipped and missing results.
gate=$(sed -n 's/^        run: \(case .*\)$/\1/p' "$pr")
test -n "$gate"
for result in success:docs:skipped success:full:success; do
    RESULT=$result bash -c "$gate"
done
for result in failure:docs:skipped success:full:skipped success:full:failure \
              success:full:cancelled success::success cancelled:full:success; do
    if RESULT=$result bash -c "$gate"; then exit 1; fi
done
just() {
    test "$CARGO_PROFILE_DEV_DEBUG/$CARGO_PROFILE_TEST_DEBUG/$CARGO_INCREMENTAL" = 0/0/0 || exit 1
    echo "just $*"
}
export -f just
test "$(bash packaging/pr-check.sh default)" = $'just default-check\njust release-check'
test "$(bash packaging/pr-check.sh diagnostics)" = 'just diagnostics-check'
test "$(bash packaging/pr-check.sh packaged)" = $'just packaged-check\njust extension-check'
if bash packaging/pr-check.sh unknown; then exit 1; fi
