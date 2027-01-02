#!/usr/bin/env bash
# Keep repository credentials outside the disposable Fedora build environment.
set -euo pipefail
if [[ $1 != check ]]; then
    test "$EXPECTED_SHA" = "$(git rev-parse HEAD)"
    test -n "$EXPECTED_VERSION"
fi
mkdir -p "$RUNNER_TEMP/candidates"
docker run --rm -v "$PWD:/src" -v "$RUNNER_TEMP/candidates:/out" \
    -e EXPECTED_VERSION -e MODE="$1" -e SUITE="${2:-}" -e OWNER="$(id -u)" \
    registry.fedoraproject.org/fedora@sha256:e6211d5eccca3efae455f5935b36c2a359b3e4a0d2350287f261786f84f13a2e \
    bash -euc '
dnf install -y dbus-daemon gzip file git gcc gcc-c++ pkgconf-pkg-config jq rpm cpio tar xz nodejs npm just ImageMagick shadow-utils util-linux findutils diffutils openssl-devel fontconfig-devel dejavu-sans-fonts libxcb libXfont2 libXau libXdmcp libxkbfile libglvnd-glx
# The disconnected bus and missing runtime tests check these tools first.
dnf install -y --setopt=install_weak_deps=False libsecret kwrite
useradd -u "$OWNER" -m builder
cd /src
runuser -u builder -- env HOME=/home/builder MODE="$MODE" SUITE="$SUITE" EXPECTED_VERSION="${EXPECTED_VERSION:-}" bash packaging/runner.sh'
