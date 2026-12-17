#!/usr/bin/env bash
# Compares Pictogram's export with what Adwair's own installer produces.
# Usage: scripts/compare-with-installer.sh /path/to/Adwair
set -euo pipefail
pack=$(realpath "$1"); cd "$(dirname "$0")/.."
cargo build --release --quiet
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
for color in blue teal red yellow; do
    bash "$pack/install.sh" -c "$color" -a -n Test -p "$tmp/installer" >/dev/null
    ./target/release/pictogram export "$pack" "$tmp/pictogram" --name Test --accent "$color" --apps >/dev/null
    diff -r --no-dereference -x icon-theme.cache -x LICENSE "$tmp/installer" "$tmp/pictogram"
    echo "$color: identical"
    rm -rf "$tmp/installer" "$tmp/pictogram"
done
