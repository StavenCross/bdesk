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
    for task; do
        echo "$task"
        if [[ $task == "${FAIL_TASK:-}" ]]; then return 1; fi
    done
}
export -f just
# Test and check output may interleave. Every required command must run and fail closed.
check_suite() {
    local suite=$1 task results
    shift
    results=$(bash packaging/pr-check.sh "$suite")
    diff -u <(printf '%s\n' "$@" | sort) <(sort <<<"$results")
    for task; do
        if FAIL_TASK=$task bash packaging/pr-check.sh "$suite" >/dev/null; then exit 1; fi
    done
}
check_suite default default-test format-check release-check default-lint
check_suite packaged packaged-test extension-check packaged-lint
check_suite diagnostics diagnostics-test diagnostics-lint
if bash packaging/pr-check.sh unknown; then exit 1; fi

# Publish only the reviewed build prerequisites. Never copy the checkout.
recipe=packaging/ci.Containerfile
grep -Fxq "FROM $(sed -n 's/^image=//p' packaging/hosted.sh)" "$recipe"
test "$(grep -E '^(COPY|ADD) ' "$recipe")" = 'COPY install-ci.sh rust-toolchain.toml /opt/ci/'
grep -Fxq 'RUN bash /opt/ci/install-ci.sh' "$recipe"

# Only explicit PR suites use the public image. Manual checks and editions stay clean.
docker() {
    printf '%s\n' "$@" | grep -E '^(ghcr.io|registry.fedoraproject.org)/'
}
export -f docker
export RUNNER_TEMP
RUNNER_TEMP=$(mktemp -d)
trap 'rmdir "$RUNNER_TEMP/candidates" "$RUNNER_TEMP"' EXIT
base=$(awk '/^FROM / {print $2}' "$recipe")
for suite in default packaged diagnostics; do
    bash packaging/hosted.sh check "$suite" | grep -Ex 'ghcr.io/stavencross/bdesk-ci@sha256:[a-f0-9]{64}' >/dev/null
done
test "$(bash packaging/hosted.sh check)" = "$base"
export EXPECTED_SHA EXPECTED_VERSION=fixture
EXPECTED_SHA=$(git rev-parse HEAD)
for edition in production diagnostics; do
    test "$(bash packaging/hosted.sh "$edition")" = "$base"
done

# The dependency stage gets manifests only and exports no placeholder binary.
deps=packaging/deps.Containerfile
test "$(grep -E '^(COPY|ADD) ' "$deps")" = 'COPY Cargo.toml Cargo.lock /seed/
COPY --from=build /export/ /opt/deps/'
grep -Fq 'cargo clean --offline -p bdesk' "$deps"

# A changed input must force a fresh build, even if the other file matches.
(
    fixture=$(mktemp -d)
    trap 'rm -r -- "$fixture"' EXIT
    cp packaging/restore-deps.sh "$fixture/"
    cd "$fixture"
    mkdir deps target
    touch Cargo.toml Cargo.lock target/marker
    cp Cargo.toml Cargo.lock deps/
    tar -cf deps/target.tar target
    export HOME="$fixture/home"
    mkdir "$HOME"
    bash restore-deps.sh deps
    test -f "$HOME/target/marker"
    mv "$HOME/target" checked
    for input in Cargo.toml Cargo.lock; do
        echo changed > "$input"
        bash restore-deps.sh deps
        test ! -e "$HOME/target"
        cp "deps/$input" .
    done
)
