#!/usr/bin/env bash
# Installs Pictogram for the current user (into ~/.local): both programs, the
# launcher entry and the icon.
#
#   scripts/install-local.sh            # build and install
#   scripts/install-local.sh --remove   # uninstall
set -euo pipefail

cd "$(dirname "$0")/.."
id="io.github.nykouu.Pictogram"
prefix="${XDG_DATA_HOME:-$HOME/.local/share}"
bin="$HOME/.local/bin"

files=(
  "$bin/pictogram-gtk"
  "$bin/pictogram"
  "$prefix/applications/$id.desktop"
  "$prefix/icons/hicolor/scalable/apps/$id.svg"
)
for lang in $(cat po/LINGUAS); do
  files+=("$prefix/locale/$lang/LC_MESSAGES/pictogram.mo")
done

refresh() {
  command -v update-desktop-database >/dev/null && update-desktop-database "$prefix/applications" || true
  command -v gtk4-update-icon-cache >/dev/null && gtk4-update-icon-cache -q -t "$prefix/icons/hicolor" || true
}

if [ "${1:-}" = "--remove" ]; then
  rm -f "${files[@]}"
  refresh
  echo "removed Pictogram from ~/.local (your packs and settings are kept)"
  exit 0
fi

cargo build --release
install -Dm755 target/release/pictogram-gtk "${files[0]}"
install -Dm755 target/release/pictogram "${files[1]}"
# The full path, because ~/.local/bin isn't always searched by the desktop.
install -d "$prefix/applications"
sed "s|^Exec=pictogram-gtk|Exec=\"$bin/pictogram-gtk\"|" "data/$id.desktop" > "${files[2]}"
install -Dm644 "data/icons/$id.svg" "${files[3]}"
# The translations, beside ~/.local/bin as the program looks for them.
po/build.sh
for lang in $(cat po/LINGUAS); do
  install -Dm644 "target/locale/$lang/LC_MESSAGES/pictogram.mo" "$prefix/locale/$lang/LC_MESSAGES/pictogram.mo"
done
refresh
echo "installed. Start Pictogram from the app launcher, or run: $bin/pictogram-gtk"
