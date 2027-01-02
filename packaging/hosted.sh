#!/usr/bin/env bash
# Keep repository credentials outside the disposable Fedora build environment.
set -euo pipefail
image=registry.fedoraproject.org/fedora@sha256:e6211d5eccca3efae455f5935b36c2a359b3e4a0d2350287f261786f84f13a2e
if [[ $1 == check && -n ${2:-} ]]; then
    image=ghcr.io/stavencross/bdesk-ci@sha256:c72bca483d5c4d69465c75beb38407030c22ab72606566ba3abf4a626fab7cea
elif [[ $1 != check ]]; then
    test "$EXPECTED_SHA" = "$(git rev-parse HEAD)"
    test -n "$EXPECTED_VERSION"
fi
mkdir -p "$RUNNER_TEMP/candidates"
docker run --rm -v "$PWD:/src" -v "$RUNNER_TEMP/candidates:/out" \
    -e EXPECTED_VERSION -e MODE="$1" -e SUITE="${2:-}" -e OWNER="$(id -u)" \
    "$image" bash -euc '
if [[ -n "$SUITE" && $MODE == check ]]; then
    cmp /opt/ci/install-ci.sh /src/packaging/install-ci.sh
    cmp /opt/ci/rust-toolchain.toml /src/rust-toolchain.toml
    dbus-uuidgen > /etc/machine-id
    ln -s /etc/machine-id /var/lib/dbus/machine-id
else
    bash /src/packaging/install-ci.sh
fi
useradd -u "$OWNER" -m builder
cd /src
runuser -u builder -- env HOME=/home/builder MODE="$MODE" SUITE="$SUITE" EXPECTED_VERSION="${EXPECTED_VERSION:-}" bash packaging/runner.sh'
