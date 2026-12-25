# Packaging Pictogram

Laid out like Transmogrify's, Flamingo Files' and Flamingo Store's
`packaging/`, with the same scripts and workflow jobs.

| System | Package | Built on | Tested on |
|---|---|---|---|
| Arch Linux and derivatives | `.pkg.tar.zst` | Arch | Arch |
| Ubuntu 24.04, Debian 13 | `.deb` (`~noble`) | Ubuntu 24.04 | Ubuntu 24.04, Debian 13 |
| Ubuntu 25.10 and newer | `.deb` (named after the newest Ubuntu) | newest Ubuntu | newest Ubuntu |
| Fedora 43+ | `.fc43.rpm` | Fedora 43 | Fedora 43, newest Fedora |
| openSUSE Tumbleweed | `.suse.rpm` | Tumbleweed | Tumbleweed |
| Anything with Flatpak | `.flatpak` (x86_64, aarch64) | GNOME 50 runtime | builds only |
| Anything else with glibc | AppImage | Arch | starts on Ubuntu 22.04 |

Every native package installs the same files: `/usr/bin/pictogram-gtk` (the
app), `/usr/bin/pictogram` (the command line), the desktop entry
`io.github.nykouu.Pictogram.desktop`, AppStream metadata, the app icon (SVG and
64–512 px PNG), the licence and the README. The AppImage has the app only.

"Tested" means installed on a fresh system, both programs started with
`--version`, and the command-line one made to create a pack with a cursor and
export it, cursor theme included (`ci/install-test.sh`).

GTK 4.14 and libadwaita 1.5 are the floor. Pictogram also links to Pango,
Cairo and libxml2 (through librsvg, which draws the icons as GTK does), which
each package names through its library dependencies. libxml2's library
changed its name in Ubuntu 25.10 (`libxml2.so.2` to `libxml2.so.16`), so there
are two `.deb` files, each built on the oldest Ubuntu it is for. Their
revision names it: `0.1.0-1~noble`.


## Releasing

```sh
packaging/bump-version.sh 0.2.0 "One-line summary"
git commit -am "Release 0.2.0" && git push
```

Then publish a release with the new tag `v0.2.0` on GitHub's release page, or
push the tag. Either one runs `release.yml`: it checks that every file states
the same version, builds and tests every package, and adds them to the release
with `SHA256SUMS`. The release notes are `docs/releases/<version>.md` if it
exists, otherwise the one-line summary.

`bump-version.sh` writes the version into `Cargo.toml`/`Cargo.lock`, the RPM
spec (with a changelog entry), the PKGBUILD and the AppStream release list.

To try a change without releasing, push it to a branch or run **Packages**
from the Actions tab. The packages are then on the run's page.

## Building one by hand

Each `build.sh` takes `deps` (installs what the build needs, as root) or an
output folder:

```sh
packaging/arch/build.sh deps && packaging/arch/build.sh out    # Arch
packaging/deb/build.sh deps && packaging/deb/build.sh out      # Debian, Ubuntu
packaging/rpm/build.sh deps && packaging/rpm/build.sh out      # Fedora, openSUSE
packaging/ci/install-test.sh out                               # install and try it (root)
```

## Each format

- **`install.sh`** puts a built Pictogram in place for packages
  (`--destdir DIR --prefix /usr`). It builds nothing but the translations,
  with `po/build.sh`, which needs `msgfmt` from gettext. To install it just
  for yourself, use `scripts/install-local.sh` (`--remove` undoes it).
- **Debian / Ubuntu:** `cargo deb -p pictogram-app`, configured in
  `crates/pictogram-app/Cargo.toml` (`[package.metadata.deb]`). Library
  dependencies are worked out from both programs, plus minimums for GTK and
  libadwaita. `deb/build.sh` builds the command-line program first, since
  cargo-deb builds only the app's own crate.
- **Fedora / openSUSE:** `rpm/pictogram.spec` builds offline from the source
  tarball and vendored crates that `rpm/make-sources.sh` makes, so it also
  works in mock, COPR and OBS. BuildRequires use `pkgconfig(...)` names, which
  both systems provide. Fedora's packages are built on Fedora 43; openSUSE's
  are named `….suse.….rpm`.
- **Arch:** `makepkg -si` in `arch/` builds the release tag's source tarball
  and runs the core tests. For the AUR, replace `sha256sums=('SKIP')` with the
  tarball's checksum. `arch/build.sh` builds the checkout instead.
- **Flatpak:** `flatpak/io.github.nykouu.Pictogram.json`, on the GNOME 50
  runtime. Packs and archives are opened through the file chooser, so the
  sandbox gets only what is picked; it may also read the system's lists of
  installed apps (to show which still need an icon) and write
  `~/.local/share/icons` (to install exported themes). An SVG editor is
  opened through the desktop, which asks which app to use. It builds offline
  from `flatpak/cargo-sources.json`; after `Cargo.lock` changes, run
  `python3 packaging/flatpak/cargo-sources.py` (CI checks this). Install a
  build with `flatpak install --user pictogram-VERSION-ARCH.flatpak`.
- **AppImage:** quick-sharun from pkgforge-dev's Anylinux-AppImages (pinned
  revision) in an Arch container. It bundles every library, glibc and its
  loader included, so it runs on older systems too.
