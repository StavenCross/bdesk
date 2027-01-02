#!/usr/bin/env bash
set -euo pipefail
dnf install -y dbus-daemon gzip file git gcc gcc-c++ pkgconf-pkg-config jq rpm cpio tar xz nodejs npm just ImageMagick shadow-utils util-linux findutils diffutils openssl-devel fontconfig-devel dejavu-sans-fonts libxcb libXfont2 libXau libXdmcp libxkbfile libglvnd-glx
# The disconnected bus and missing runtime tests check these tools first.
dnf install -y --setopt=install_weak_deps=False libsecret kwrite
dnf clean all
