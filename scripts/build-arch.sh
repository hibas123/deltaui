#!/usr/bin/env bash
# Builds the gallery and Theme Studio as Arch packages (needs makepkg and the PKGBUILD's
# makedepends installed, or MAKEPKG_FLAGS=--nodeps; never run it as root).
#   DELTAUI_VERSION=1.2.3 scripts/build-arch.sh
# Output: dist/deltaui-gallery-<version>-<rel>-<arch>.pkg.tar.zst and
#         dist/deltaui-theme-studio-<version>-<rel>-<arch>.pkg.tar.zst
set -euo pipefail

cd "$(dirname "$0")/.."
ROOT=$PWD
export DELTAUI_SRC=$ROOT
DELTAUI_VERSION=${DELTAUI_VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)}
# pkgver may not contain hyphens; tags like v1.2.3-rc1 become 1.2.3.rc1.
export DELTAUI_VERSION=$(printf '%s' "${DELTAUI_VERSION#v}" | tr - .)

mkdir -p dist
cd packaging/arch
# shellcheck disable=SC2086
PKGDEST="$ROOT/dist" makepkg --force --noconfirm --cleanbuild ${MAKEPKG_FLAGS:-}
ls "$ROOT"/dist/deltaui-*.pkg.tar.zst
