#!/usr/bin/env bash
# Only the disposable PR builder calls this. Cargo still checks fingerprints.
set -euo pipefail
deps=${1:?image dependency directory}
if cmp -s Cargo.toml "$deps/Cargo.toml" && cmp -s Cargo.lock "$deps/Cargo.lock"; then
    echo 'Restoring precompiled Rust dependencies'
    tar -C "$HOME" -xf "$deps/target.tar"
else
    echo 'Dependency inputs changed, compiling from scratch'
fi
