#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Put a built Pictogram in place, for packages:
#
#   ./install.sh --destdir DIR --prefix /usr
#
# Builds nothing (cargo build --release does). To install it just for
# yourself, use scripts/install-local.sh.
set -eu

ID=io.github.nykouu.Pictogram
HERE=$(cd "$(dirname "$0")" && pwd)
PREFIX=/usr/local
DESTDIR=""

while [ $# -gt 0 ]; do
    case "$1" in
        --prefix) PREFIX=$2; shift ;;
        --destdir) DESTDIR=$2; shift ;;
        -h|--help) sed -n '3,8p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "install.sh: unknown option: $1 (try --help)" >&2; exit 1 ;;
    esac
    shift
done

BUILT="${CARGO_TARGET_DIR:-$HERE/target}/release"
for program in pictogram-gtk pictogram; do
    [ -x "$BUILT/$program" ] || { echo "install.sh: build first: cargo build --release" >&2; exit 1; }
done
SHARE="$DESTDIR$PREFIX/share"

install -D -m 0755 "$BUILT/pictogram-gtk" "$DESTDIR$PREFIX/bin/pictogram-gtk"
install -D -m 0755 "$BUILT/pictogram" "$DESTDIR$PREFIX/bin/pictogram"
install -D -m 0644 "$HERE/data/$ID.desktop" "$SHARE/applications/$ID.desktop"
install -D -m 0644 "$HERE/data/$ID.metainfo.xml" "$SHARE/metainfo/$ID.metainfo.xml"
install -D -m 0644 "$HERE/data/icons/$ID.svg" "$SHARE/icons/hicolor/scalable/apps/$ID.svg"
for size in 64 128 256 512; do
    install -D -m 0644 "$HERE/data/icons/hicolor/${size}x${size}/apps/$ID.png" "$SHARE/icons/hicolor/${size}x${size}/apps/$ID.png"
done
"$HERE/po/build.sh"
for lang in $(cat "$HERE/po/LINGUAS"); do
    install -D -m 0644 "${CARGO_TARGET_DIR:-$HERE/target}/locale/$lang/LC_MESSAGES/pictogram.mo" "$SHARE/locale/$lang/LC_MESSAGES/pictogram.mo"
done
