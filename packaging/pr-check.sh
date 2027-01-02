#!/usr/bin/env bash
# Throwaway PR targets never need incremental state or debugger symbols.
set -euo pipefail
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0
case "$1" in
    default)
        just default-check
        just release-check
        ;;
    packaged)
        just packaged-check
        just extension-check
        ;;
    diagnostics) just diagnostics-check ;;
    *) exit 1 ;;
esac
