# SPDX-License-Identifier: GPL-3.0-or-later
# Fedora and openSUSE. Builds offline from the source tarball and a tarball of
# vendored crates; packaging/rpm/make-sources.sh makes both.
Name:           pictogram
Version:        0.2.0
Release:        1%{?dist}
Summary:        Edit icon packs and cursor themes
# Pictogram is GPL-3.0-or-later; the vendored Rust crates are
# MIT/Apache-2.0/BSD/ISC/Zlib/Unicode/MPL-2.0.
License:        GPL-3.0-or-later
URL:            https://github.com/nykouu/pictogram
Source0:        %{name}-%{version}.tar.gz
Source1:        %{name}-%{version}-vendor.tar.xz

BuildRequires:  cargo >= 1.92
BuildRequires:  rust >= 1.92
BuildRequires:  gcc
BuildRequires:  pkgconfig(gtk4) >= 4.14
BuildRequires:  pkgconfig(libadwaita-1) >= 1.5
BuildRequires:  pkgconfig(libxml-2.0)
BuildRequires:  pkgconfig(pangocairo)
BuildRequires:  desktop-file-utils
BuildRequires:  gettext

Requires:       hicolor-icon-theme

%description
Pictogram opens a Linux icon theme, or starts a new one, and shows every icon
in it with its light and dark versions side by side, next to the installed
apps that still need one. It replaces and builds icons, makes accent-colored
versions, marks shapes that take the desktop's colors, edits cursors and
exports installable themes. The pictogram command does the same from a
terminal.

%prep
%autosetup -n %{name}-%{version} -a 1
mkdir -p .cargo
cat > .cargo/config.toml <<'CFG'
[source.crates-io]
replace-with = "vendored-sources"

[source.vendored-sources]
directory = "vendor"
CFG

%build
export RUSTFLAGS="%{?build_rustflags}"
cargo build --release --locked --offline

%install
./install.sh --prefix %{_prefix} --destdir %{buildroot}
%find_lang %{name}

%check
desktop-file-validate %{buildroot}%{_datadir}/applications/io.github.nykouu.Pictogram.desktop
%{buildroot}%{_bindir}/pictogram-gtk --version
%{buildroot}%{_bindir}/pictogram --version

%files -f %{name}.lang
%license LICENSE
%doc README.md
%{_bindir}/pictogram-gtk
%{_bindir}/pictogram
%{_datadir}/applications/io.github.nykouu.Pictogram.desktop
%{_datadir}/metainfo/io.github.nykouu.Pictogram.metainfo.xml
%{_datadir}/icons/hicolor/*/apps/io.github.nykouu.Pictogram.*

%changelog
* Mon Dec 28 2026 nykouu <nykouu@users.noreply.github.com> - 0.2.0-1
- Gradients can keep their shading in Color Roles, Build Icon has a library of your own background shapes, and Pictogram is translated into Spanish, German, French and Brazilian Portuguese

* Sat Dec 19 2026 nykouu <nykouu@users.noreply.github.com> - 0.1.0-1
- First release: icon packs and cursor themes, accent versions, icons built from a logo, and icons that follow the color scheme
