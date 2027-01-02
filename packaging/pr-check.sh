#!/usr/bin/env bash
# Throwaway PR targets never need incremental state or debugger symbols.
set -euo pipefail
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0
suite=$1
case "$suite" in
    default) set -- format-check release-check ;;
    packaged) set -- extension-check ;;
    diagnostics) set -- ;;
    *) exit 1 ;;
esac

# Cargo serializes compilation but releases its lock while the tests run.
# Wait for both paths even if the foreground checks fail.
just "$suite-test" &
tests=$!
status=0
just "$@" "$suite-lint" || status=$?
wait "$tests" || status=$?
exit "$status"
