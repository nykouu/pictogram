#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Install the package built for this system from DIR and check that it runs:
#   packaging/ci/install-test.sh DIR
# Run as root in a fresh container of the target system (the Packages
# workflow does this for each distribution). Both programs must find all of
# their libraries and answer --version, and the command-line one must make a
# pack and export it.
set -eu
DIR=${1:?usage: $0 DIR}
. /etc/os-release
echo "== $PRETTY_NAME"
case " $ID ${ID_LIKE:-} " in
    *" arch "*)
        pacman -Syu --noconfirm
        pacman -U --noconfirm "$DIR"/*.pkg.tar.zst ;;
    *" debian "*|*" ubuntu "*)
        export DEBIAN_FRONTEND=noninteractive
        apt-get update
        apt-get install -y "$(realpath "$DIR"/*.deb)" ;;
    *" fedora "*)
        dnf install -y "$DIR"/*.rpm ;;
    *" suse "*|*" opensuse "*)
        # openSUSE's download server often times out; it recovers in minutes.
        for try in 1 2 3 4 5 6; do
            zypper --non-interactive refresh && break
            echo "try $try failed; waiting"
            sleep 90
        done
        zypper --non-interactive --no-gpg-checks install --force-resolution --allow-unsigned-rpm "$DIR"/*.rpm ;;
    *) echo "no installer for $ID" >&2; exit 1 ;;
esac
for program in pictogram-gtk pictogram; do
    path=$(command -v "$program") || { echo "$program: not installed" >&2; exit 1; }
    if ldd "$path" | grep "not found"; then
        echo "$program: libraries missing" >&2
        exit 1
    fi
    "$program" --version
done
# A new pack, a cursor in it, and the themes made from it.
work=$(mktemp -d)
cat > "$work/arrow.svg" <<'SVG'
<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32"><path d="M4 4v22l6-6 4 9 3-1-4-9h8z"/></svg>
SVG
pictogram new "$work" Test
pictogram replace-cursor "$work/Test" default "$work/arrow.svg" --hotspot 4,4
pictogram export "$work/Test" "$work/themes" --cursor-theme
test -f "$work/themes/Test/index.theme"
test -f "$work/themes/Test-cursors/cursors/default"
case " $(. /etc/os-release; echo "$ID ${ID_LIKE:-}") " in
    *" arch "*) files="pacman -Qlq pictogram" ;;
    *" debian "*|*" ubuntu "*) files="dpkg -L pictogram" ;;
    *) files="rpm -ql pictogram" ;;
esac
$files | grep 'LC_MESSAGES/pictogram.mo$' || { echo "the package has no translations" >&2; exit 1; }
echo "== installed and runs"
