#!/usr/bin/env bash
# Builds Pictogram and installs it for the current user, under ~/.local.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --release
id=io.github.nykouu.Pictogram
data=${XDG_DATA_HOME:-$HOME/.local/share}
bin=$HOME/.local/bin
install -Dm755 target/release/pictogram-gtk "$bin/pictogram-gtk"
install -Dm755 target/release/pictogram "$bin/pictogram"
install -Dm644 "crates/pictogram-app/data/$id.svg" "$data/icons/hicolor/scalable/apps/$id.svg"
install -d "$data/applications"
# The full path, because ~/.local/bin isn't always searched by the desktop.
sed "s|^Exec=pictogram-gtk|Exec=\"$bin/pictogram-gtk\"|" "crates/pictogram-app/data/$id.desktop" > "$data/applications/$id.desktop"
echo "Installed. Pictogram is in the app list."
