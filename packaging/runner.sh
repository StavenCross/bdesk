#!/usr/bin/env bash
# Bootstrap only inside the hosted container. The repository pins the toolchain.
set -euo pipefail
test "$EUID" != 0
if [[ $MODE != check || -z ${SUITE:-} ]]; then
    curl -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain none
    export PATH="$HOME/.cargo/bin:$PATH"
fi
cargo fetch --locked
bash packaging/inputs.sh "$HOME/.cache/bdesk-inputs"
for part in provider extension; do
    (cd "$part"; npm ci --ignore-scripts --no-fund --no-audit)
done
if [[ $MODE == check && -n ${SUITE:-} ]]; then
    bash packaging/restore-deps.sh /opt/deps
    export CARGO_TARGET_DIR="$HOME/target"
    bash packaging/pr-check.sh "$SUITE"
elif [[ $MODE == check ]]; then
    just check
    just extension-check
else
    test "$EXPECTED_VERSION" = "$(cargo metadata --locked --offline --no-deps --format-version 1 | jq -r '.packages[0].version')"
    just package "$MODE" /out
fi
