#!/usr/bin/env bash
# Bootstrap only inside the hosted container. The repository pins the toolchain.
set -euo pipefail
test "$EUID" != 0
curl -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain none
export PATH="$HOME/.cargo/bin:$PATH"
if [[ $MODE == check && -d /downloads/cargo ]]; then
    mkdir -p "$HOME/.cargo/registry" "$HOME/.npm"
    ln -s /downloads/cargo "$HOME/.cargo/registry/cache"
    ln -s /downloads/npm "$HOME/.npm/_cacache"
fi
cargo fetch --locked
bash packaging/inputs.sh "$HOME/.cache/bdesk-inputs"
for part in provider extension; do
    (cd "$part"; npm ci --ignore-scripts --no-fund --no-audit)
done
if [[ $MODE == check ]]; then
    just check
    just extension-check
else
    test "$EXPECTED_VERSION" = "$(cargo metadata --locked --offline --no-deps --format-version 1 | jq -r '.packages[0].version')"
    just package "$MODE" /out
fi
