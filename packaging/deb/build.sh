#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Build the .deb (Debian, Ubuntu) from this checkout with cargo-deb (its
# settings are [package.metadata.deb] in crates/pictogram-app/Cargo.toml):
#   packaging/deb/build.sh deps     install what the build needs (root)
#   packaging/deb/build.sh [DIR]    build into DIR (default: ./out)
# The app links libxml2 (through librsvg), whose library changed its name in
# Ubuntu 25.10, so a package is for the system it was built on and newer ones
# with the same libxml2. On Ubuntu the revision says which: 0.1.0-1~noble.
set -eu
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
cd "$ROOT"
if [ "${1:-}" = deps ]; then
    export DEBIAN_FRONTEND=noninteractive
    apt-get update
    apt-get install -y --no-install-recommends ca-certificates curl git build-essential pkg-config dpkg-dev python3 gettext \
        libgtk-4-dev libadwaita-1-dev libxml2-dev desktop-file-utils appstream
    exit 0
fi
OUT=$(realpath -m "${1:-$ROOT/out}")
if ! command -v cargo >/dev/null; then
    [ -f "$HOME/.cargo/env" ] || curl -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal
    . "$HOME/.cargo/env"
fi
command -v cargo-deb >/dev/null || cargo install --locked cargo-deb
# The command-line program goes in the same package.
cargo build --release --locked -p pictogram-cli
po/build.sh
. /etc/os-release
if [ "$ID" = ubuntu ]; then
    cargo deb --locked -p pictogram-app --deb-revision "1~$VERSION_CODENAME"
else
    cargo deb --locked -p pictogram-app
fi
deb=$(ls -t target/debian/*.deb | head -n1)
dpkg-deb -I "$deb"
mkdir -p "$OUT"
cp "$deb" "$OUT"/
ls "$OUT"
