#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Compiles the translations into target/locale/LANG/LC_MESSAGES/pictogram.mo.
# Needs msgfmt, from gettext.
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
OUT="${CARGO_TARGET_DIR:-$ROOT/target}/locale"
command -v msgfmt >/dev/null || { echo "po/build.sh: msgfmt is needed for the translations (install gettext)" >&2; exit 1; }
for lang in $(cat "$ROOT/po/LINGUAS"); do
    mkdir -p "$OUT/$lang/LC_MESSAGES"
    msgfmt --check -o "$OUT/$lang/LC_MESSAGES/pictogram.mo" "$ROOT/po/$lang.po"
done
