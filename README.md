# Pictogram

An editor for Linux icon packs, for GNOME and KDE. Pictogram is a working title.

Opens a source repo laid out like [Adwair](https://github.com/kusaida/Adwair)'s,
or any finished icon theme. It shows every icon in light and dark, finds missing
dark versions and installed apps the pack doesn't cover, and edits icons, their
names and their accent colors, all with undo. Nothing is written until **Save**,
and then only the files that changed.

**Edit** opens a working copy in your SVG editor. Each time you save there, the
icon in Pictogram updates as one more change you can undo.

**New Icon** puts a logo on one of the pack's backgrounds, or on two colors of your
own, for the light and the dark version together. The size, position and colors can
be changed again later. Backgrounds come from `make/templates` and from a
`pictogram/templates` folder of your own.

**Color Scheme** is for icons that take the desktop's colors, using KDE's
`current-color-scheme` convention: shapes are marked with a class such as
`ColorScheme-Background` or `ColorScheme-Accent` and filled with `currentColor`, and
the style sheet gives each class a color. KDE swaps that sheet for the desktop's
colors, other desktops and shells can do the same, and elsewhere the colors in the
file show. **Color Roles** in the side pane opens an icon large: click a shape, or
pick it from the list, and make it the backdrop, the accent, text or one of KDE's
other colors. Clicking again goes to its group and then to what is under it. Light
and dark drawings are marked apart, and each change can be undone. **Same in Other
Icons…** finds the chosen shape in many icons at once, by its place and size, by
its exact geometry or by its color, shows each icon as it will look, lets you leave
some out with a click, and marks the rest as one step to undo. Marked icons are shown in a light and a dark style, in an accent of your
choice. When the pack says `FollowsColorScheme=true` (**Icons Follow Color Scheme**
in the menu), **Color Scheme** under To Do lists icons with no marks, marks without a
style sheet, sheets with other rules in them and colors that won't follow. Accent
versions of a marked icon show their own accent where nothing recolors them.

**Cursors** shows a pack's cursors on light and dark, playing the moving ones, with
the hotspot marked. Click the preview to move the hotspot. Replace a cursor with one
SVG, or with several or a folder of them for a moving one, and change the size it is
drawn for and the time of each frame. Saving writes the SVGs in Plasma's
`cursors_scalable` layout and makes the Xcursor file again at the pack's sizes, so
the cursors work on GNOME and KDE alike. Themes that only have Xcursor files, as most
downloaded ones do, can be looked at and have their hotspots moved. **Missing Cursors**
lists the usual cursors a pack doesn't have yet.

**Export Pack** makes themes for GNOME and KDE: installed for you, as folders, or as
an archive, in one color or in all of them. Folders can also follow Plasma's accent
color by themselves. The cursors come along, and can also be exported as a cursor
theme of their own.

Choices that the icons can't show, such as which hues follow the accent, are kept
in `pictogram.toml` in the pack's folder. Logos of built icons are in `pictogram/logos`.

## Installing

[Releases](https://github.com/nykouu/pictogram/releases) have packages for
Arch, Ubuntu 24.04+, Debian 13+, Fedora 43+ and openSUSE Tumbleweed, a Flatpak,
and an AppImage for everything else. Ubuntu has two `.deb` files: the one ending in
`~noble` is for Ubuntu 24.04 and Debian 13, the other for newer Ubuntu. `packaging/README.md` describes how they are
made.

## Building

Needs Rust 1.92+, GTK 4.14+ and libadwaita 1.5+. On Arch and CachyOS:

```sh
sudo pacman -S --needed base-devel rust gtk4 libadwaita libxml2 gettext
```

Run it from here:

```sh
cargo run --release --bin pictogram-gtk -- ~/path/to/pack
```

To add it to your app launcher, run `scripts/install-local.sh`; `--remove`
undoes it. `gettext` builds the translations; `cargo run` alone shows
English.

## Translations

Pictogram is in English, Spanish, German, French and Brazilian Portuguese.
The texts are in `po/`. `python3 po/extract.py` reads them from the sources
into `po/pictogram.pot`; then `msgmerge -U po/LANG.po po/pictogram.pot`
updates a language, and a new language needs its code in `po/LINGUAS`.
`po/build.sh` compiles them, and `PICTOGRAM_LOCALEDIR=target/locale cargo run
--release --bin pictogram-gtk` shows them without installing. The current
translations were not checked by native speakers yet. The `pictogram`
command stays in English.

## Command line

`cargo build --release` also makes `target/release/pictogram`.

| Command | What it does |
|---|---|
| `info PACK` | Counts drawings, names and dark versions, and lists broken links |
| `list PACK [--search TEXT] [--no-dark]` | Lists drawings |
| `show PACK ICON` | Shows every name an icon has |
| `replace PACK ICON NEW.svg [--dark]` | Replaces an icon for all of its names |
| `split PACK NAME` | Turns an extra name into its own icon |
| `new FOLDER NAME` | Starts an empty pack |
| `unpack ARCHIVE FOLDER` | Unpacks a `.tar.gz`, `.tar.xz` or `.zip` pack |
| `backgrounds PACK` | Lists the backgrounds that icons can be built on |
| `build PACK ICON LOGO.svg --background NAME [--dark-background NAME]` | Builds an icon from a background and a logo |
| `add-name PACK ICON NAME`, `remove-name PACK NAME` | Edits names |
| `accent PACK ICON hue\|swap\|off [--hues 195-240] [--saturation 40]` | Chooses how an icon follows the accent and remakes its nine versions |
| `shapes PACK ICON [--dark]` | Lists an icon's shapes and groups with their colors and roles |
| `mark PACK ICON ROLE SHAPE… [--dark]` | Gives shapes a role such as `backdrop`, `accent` or `text`, or `none` to take it away |
| `color-role PACK ICON COLOR ROLE [--dark] [--everywhere]` | Gives every shape of one color a role, in one icon or in all |
| `mark-matching PACK ICON SHAPE ROLE [--place] [--within DIR] [--dark] [--dry-run]` | Gives the same shape a role in every icon, such as each app icon's backdrop |
| `scheme-check PACK [--marked-only]` | Lists icons that don't follow the color scheme yet, and why |
| `follows-color-scheme PACK true\|false` | Sets `FollowsColorScheme` in `index.theme` |
| `cursors PACK [--missing]` | Lists the cursors and their names, or the usual ones the pack lacks |
| `replace-cursor PACK CURSOR NEW.svg… [--delay MS] [--hotspot X,Y] [--nominal SIZE]` | Draws a cursor anew from one SVG, or several or a folder for a moving one |
| `hotspot PACK CURSOR X,Y` | Moves the point that clicks |
| `add-cursor-name PACK CURSOR NAME`, `remove-cursor-name PACK NAME` | Edits cursor names |
| `export PACK FOLDER [--name] [--accent] [--apps] [--live] [--replace] [--cursor-theme]` | Writes installable themes, or an archive if `FOLDER` ends in `.tar.gz` |

`PACK` is a source repo laid out like Adwair's or a finished theme. Editing
commands save straight away, so keep the pack in Git.

## Tests

```sh
cargo test
ADWAIR_DIR=~/Projects/Adwair cargo test --release --test adwair --test cursors
BREEZE_DIR=~/src/breeze-icons/icons cargo test --release --test scheme
scripts/compare-with-installer.sh ~/Projects/Adwair
```

## Layout

- `crates/pictogram-core`: opens, edits, saves and exports packs. No interface code.
- `crates/pictogram-cli`: the `pictogram` command.
- `crates/pictogram-app`: the libadwaita app, `pictogram-gtk`.
- `data`: the desktop entry, AppStream metadata and app icon.
- `po`: translations.
- `packaging`: packages for each system, and the scripts that make releases. See `packaging/README.md`.

## License

GPL-3.0-or-later

The accent color math follows `make/generator/colors.py` from
[Adwair](https://github.com/kusaida/Adwair) by kusaida, also GPL-3.0.
